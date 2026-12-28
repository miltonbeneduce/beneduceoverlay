mod effects;
#[cfg(test)]
mod tests;

#[cfg(test)]
use effects::classify_entity;
pub use effects::{
    CoverageWarning, EffectSource, ObservedMinion, UnsupportedEffect, board_minions,
    combat_effects, secret_deity, unsupported_effects,
};
use effects::{
    SECRET_DEITY, board_minions_with_carrier, board_minions_with_mode, dedup_unsupported_effects,
    entity_to_minion, hand_minions, has_card, opening_only_effects, push_unsupported,
    secret_deity_raw, side_beetle_bonus, side_deathrattles_triggered, side_tasty_lobster_level,
    unsupported_effects_for_snapshot,
};

#[cfg(test)]
use crate::Keyword;
pub(crate) use crate::rules::hero_powers::{FRAGRANT_PHYLACTERY, TENTACULAR, WINGMEN};
use crate::rules::{
    hero_powers::{BROODMOTHER, IMPENDING_SACRIFICE, TENTACULAR_DBF_ID, WINGMEN_BUFF},
    quest_rewards,
    spells_enchantments::DIREMUCK_ENCH,
    trinkets::SOUL_FERMENTER,
};

const PUTRICIDE_STITCH_ENCH: &str = "ICC_828e";
use crate::{
    CombatEffects, DeityKind, DuoScenario, DuoTeam, DuoWarband, FragrantPhylactery, Scenario,
    Settings, Simulation, SpaceSummon, StartMode, Warband,
};
use anyhow::{Context, Result, ensure};
use bg_card_db::Card;
use bg_state_engine::{Combat, CombatSide, DamageCap, DuosCombat, Fighter, SideSnapshot, Teammate};
use serde::Serialize;
use std::num::NonZeroI32;

pub(crate) const LOCK_AND_LOAD: &str = "BG22_HERO_000p_Alt";

#[derive(Debug, Serialize)]
pub struct Estimate {
    pub simulation: Simulation,
    pub cards_absent_from_catalog: usize,
    pub minions_with_unmodeled_effects: usize,
    pub coverage_warnings: Vec<CoverageWarning>,
    /// Every logged combat card or effect that the simulator does not implement. When this
    /// is not empty the odds leave out at least one mechanic and must not be shown as exact.
    pub unsupported_effects: Vec<UnsupportedEffect>,
}

const GHOST_HEALTH: u16 = 999;

/// True when the opponent is the ghost of an eliminated player.
pub fn is_ghost(combat: &Combat) -> bool {
    combat.observed_ghost == Some(true)
        || combat
            .observed_opponent_hero
            .as_deref()
            .is_some_and(|hero| hero.starts_with("TB_BaconShop_HERO_KelThuzad"))
        || combat
            .snapshot
            .as_deref()
            .and_then(|snapshot| snapshot.opposing.hero.as_ref())
            .is_some_and(|hero| hero.is_kel_thuzad())
}

#[derive(Debug, PartialEq, Eq)]
struct WingmenOpening {
    side: CombatSide,
    confirmed: bool,
    enemy_empty: bool,
}

fn verify_wingmen_buffs(
    board: &[bg_state_engine::Minion],
    before: &bg_state_engine::SideSnapshot,
    after: &bg_state_engine::SideSnapshot,
    source: u32,
) -> bool {
    if source == 0 || board.len() != after.minions.len() {
        return false;
    }
    board.iter().enumerate().all(|(position, unit)| {
        let Some(entity) = after
            .minions
            .iter()
            .find(|entity| entity.entity_id == unit.entity_id)
        else {
            return false;
        };
        let mut buffs = entity
            .enchantments
            .iter()
            .filter(|effect| effect.card_id.as_deref() == Some(WINGMEN_BUFF));
        let edge = position == 0 || position + 1 == board.len();
        if !edge {
            return buffs.next().is_none();
        }
        let Some(buff) = buffs.next() else {
            return false;
        };
        buffs.next().is_none()
            && buff.tag_i64("CREATOR") == Some(i64::from(source))
            && buff.tag_i64("ATTACHED") == Some(i64::from(unit.entity_id))
            && before
                .minions
                .iter()
                .flat_map(|entity| &entity.enchantments)
                .all(|effect| effect.entity_id != buff.entity_id)
    })
}

fn verified_wingmen_start(combat: &Combat) -> Option<WingmenOpening> {
    let start = combat.start.as_ref()?;
    let before = start.snapshot.as_ref()?;
    let after = combat.snapshot.as_ref()?;
    let enemy_empty = combat.friendly.is_empty() != combat.opposing.is_empty();
    let side = if enemy_empty {
        if combat.friendly.is_empty() {
            CombatSide::Opposing
        } else {
            CombatSide::Friendly
        }
    } else {
        combat.setup.first_attacker?
    };
    let (owner_before, owner_after, other_before, other_after, owner_board) = match side {
        CombatSide::Friendly => (
            &before.friendly,
            &after.friendly,
            &before.opposing,
            &after.opposing,
            combat.friendly.as_slice(),
        ),
        CombatSide::Opposing => (
            &before.opposing,
            &after.opposing,
            &before.friendly,
            &after.friendly,
            combat.opposing.as_slice(),
        ),
    };
    let trigger = combat.setup.first_attack_wingmen_source;
    let active_power = |state: &bg_state_engine::SideSnapshot| {
        state
            .hero_powers
            .iter()
            .find(|entity| entity.card_id.as_deref() == Some(WINGMEN))
            .map(|entity| entity.entity_id)
    };
    let from_active =
        active_power(owner_before).filter(|id| active_power(owner_after) == Some(*id));
    let source = trigger.or(from_active)?;
    let confirmed = (trigger.is_some() || enemy_empty)
        && verify_wingmen_buffs(owner_board, owner_before, owner_after, source);
    if owner_before.seat != owner_after.seat
        || other_before.seat != other_after.seat
        || (!confirmed && (from_active.is_none() || trigger.is_some()))
        || has_card(&owner_before.hero_powers, WINGMEN) > 1
        || has_card(&owner_after.hero_powers, WINGMEN) > 1
        || active_power(owner_before).is_some_and(|id| id != source)
        || active_power(owner_after).is_some_and(|id| id != source)
        || has_card(&other_before.hero_powers, WINGMEN) != 0
        || has_card(&other_after.hero_powers, WINGMEN) != 0
    {
        return None;
    }
    for (current, previous, is_owner) in [
        (
            &combat.friendly,
            &start.friendly,
            side == CombatSide::Friendly,
        ),
        (
            &combat.opposing,
            &start.opposing,
            side == CombatSide::Opposing,
        ),
    ] {
        if current.len() != previous.len()
            || (is_owner && current.is_empty())
            || (is_owner
                && !enemy_empty
                && Some(current[0].position) != combat.setup.first_attacker_position)
        {
            return None;
        }
        let len = current.len();
        for (index, (current, previous)) in current.iter().zip(previous).enumerate() {
            let boosted = is_owner && (index == 0 || index + 1 == len);
            let attack = previous.attack?.checked_add(if boosted { 2 } else { 0 })?;
            let health = previous.health?.checked_add(if boosted { 1 } else { 0 })?;
            if current.entity_id != previous.entity_id
                || current.position != previous.position
                || current.card_id != previous.card_id
                || current.keywords != previous.keywords
                || current.attack != Some(attack)
                || current.health != Some(health)
            {
                return None;
            }
        }
    }
    Some(WingmenOpening {
        side,
        confirmed,
        enemy_empty,
    })
}

fn has_other_opening_effect(snapshot: &bg_state_engine::CombatSnapshot) -> bool {
    let active = |entity: &bg_state_engine::EntityState| {
        entity.card_id.as_deref().is_some_and(|id| {
            id != WINGMEN
                && crate::relevance::lookup(id).is_some_and(|entry| {
                    entry.relevance == crate::relevance::Relevance::StartOfCombat
                        || entry.reason.contains("start of combat")
                        || entry.reason.contains("you have space")
                })
        })
    };
    let has_effect = |entity: &bg_state_engine::EntityState| {
        active(entity) || entity.enchantments.iter().any(active)
    };
    snapshot
        .game
        .iter()
        .chain(&snapshot.anomalies)
        .any(has_effect)
        || [&snapshot.friendly, &snapshot.opposing]
            .into_iter()
            .any(|side| {
                side.player
                    .iter()
                    .chain(side.hero.iter())
                    .chain(&side.hero_powers)
                    .chain(&side.trinkets)
                    .chain(&side.quests)
                    .chain(&side.minions)
                    .chain(&side.hand)
                    .chain(&side.other)
                    .any(has_effect)
            })
}

fn logged_phylactery_slot(
    state: &bg_state_engine::SideSnapshot,
    board: &[bg_state_engine::Minion],
) -> Option<(std::num::NonZeroU8, i32)> {
    if has_card(&state.hero_powers, FRAGRANT_PHYLACTERY) != 1 {
        return None;
    }
    let mut carriers = state.minions.iter().flat_map(|minion| {
        minion.enchantments.iter().filter_map(move |enchantment| {
            enchantment
                .card_id
                .as_deref()
                .filter(|id| IMPENDING_SACRIFICE.contains(id))
                .map(|_| minion)
        })
    });
    let carrier = carriers.next()?;
    if carriers.next().is_some() || carrier.entity_id == 0 || carrier.card_id.is_none() {
        return None;
    }
    let index = board
        .iter()
        .position(|unit| unit.entity_id == carrier.entity_id && unit.card_id == carrier.card_id)?;
    let slot = std::num::NonZeroU8::new(u8::try_from(index + 1).ok()?)?;
    let maximum = i32::try_from(carrier.tag_i64("HEALTH")?).ok()?;
    let remaining = board[index].health?;
    let damage_taken = maximum
        .checked_sub(remaining)
        .filter(|&damage| damage >= 0)?;
    Some((slot, damage_taken))
}

fn logged_tentacular(
    state: &bg_state_engine::SideSnapshot,
    board_size: usize,
) -> Result<Option<NonZeroI32>, &'static str> {
    let mut powers = state
        .hero_powers
        .iter()
        .filter(|power| power.card_id.as_deref() == Some(TENTACULAR));
    let Some(power) = powers.next() else {
        if state.hero_powers.is_empty()
            && state
                .hero
                .as_ref()
                .and_then(|hero| hero.tag_i64("HERO_POWER"))
                == Some(TENTACULAR_DBF_ID)
        {
            return Err("The hero advertises Tentacular but its active entity was not captured");
        }
        return Ok(None);
    };
    if power.entity_id == 0 || powers.next().is_some() {
        return Err("The active Tentacular entity is ambiguous");
    }
    let has_tentacle = state.minions.iter().any(|minion| {
        minion
            .card_id
            .as_deref()
            .is_some_and(|id| id.starts_with("BG23_HERO_201pt"))
            && minion.tag_i64("CREATOR") == Some(i64::from(power.entity_id))
    });
    match power.tag_i64("TAG_SCRIPT_DATA_NUM_2") {
        Some(0) if has_tentacle => Ok(None),
        Some(0) => Err("The summon is marked spent but no Tentacle is linked to this power"),
        Some(1) if has_tentacle => {
            Err("The log marks the power as ready and also shows its Tentacle")
        }
        Some(1) if board_size == crate::MAX_BOARD_SIZE => power
            .tag_i64("TAG_SCRIPT_DATA_NUM_1")
            .and_then(|value| i32::try_from(value).ok())
            .filter(|&value| value > 0)
            .and_then(NonZeroI32::new)
            .map(Some)
            .ok_or("The summoned Tentacle's size is missing from the log"),
        Some(1) => Err("The power is still ready despite a free slot at the first logged attack"),
        _ => Err("The power's summon readiness is missing from the log"),
    }
}

fn apply_logged_tentacular(
    state: &bg_state_engine::SideSnapshot,
    side: CombatSide,
    warband: &mut Warband,
    unsupported: &mut Vec<UnsupportedEffect>,
) {
    let is_tentacular = |effect: &UnsupportedEffect| {
        effect.side == Some(side)
            && effect.source == EffectSource::HeroPower
            && effect.card_id.as_deref() == Some(TENTACULAR)
    };
    match logged_tentacular(state, warband.minions.len()) {
        Ok(stats) => {
            warband.effects.tentacular = stats;
            unsupported.retain(|effect| !is_tentacular(effect));
        }
        Err(detail) => {
            if let Some(warning) = unsupported.iter_mut().find(|effect| is_tentacular(effect)) {
                warning.detail = detail.into();
            } else {
                unsupported.push(UnsupportedEffect {
                    side: Some(side),
                    source: EffectSource::HeroPower,
                    card_id: Some(TENTACULAR.into()),
                    name: "Tentacular".into(),
                    carrier: None,
                    detail: detail.into(),
                    count: 1,
                });
            }
        }
    }
}

fn apply_logged_broodmother(
    state: &SideSnapshot,
    side: CombatSide,
    unsupported: &mut Vec<UnsupportedEffect>,
) {
    let mut broodmothers = state
        .hero_powers
        .iter()
        .filter(|power| power.card_id.as_deref() == Some(BROODMOTHER))
        .peekable();
    if broodmothers.peek().is_none() {
        return;
    }
    let all_scaled = broodmothers.all(|power| {
        power
            .script_num(1)
            .and_then(|n| i32::try_from(n).ok())
            .is_some_and(|n| n >= 1)
    });
    if all_scaled {
        unsupported.retain(|effect| {
            !(effect.side == Some(side)
                && effect.source == EffectSource::HeroPower
                && effect.card_id.as_deref() == Some(BROODMOTHER))
        });
    }
}

fn putricide_part_already_in_carrier_tags(card: &Card, start_mode: StartMode) -> bool {
    let Some(entry) = crate::relevance::lookup(&card.id) else {
        return false;
    };
    if entry.relevance == crate::relevance::Relevance::NoCombatEffect {
        return true;
    }
    if start_mode == StartMode::FirstAttackSnapshot
        && entry.relevance == crate::relevance::Relevance::StartOfCombat
    {
        return true;
    }
    let non_recruit: Vec<&str> = card
        .mechanics
        .iter()
        .map(String::as_str)
        .filter(|m| !crate::coverage::is_recruit_mechanic(m))
        .collect();
    !non_recruit.is_empty()
        && non_recruit.iter().all(|m| {
            matches!(
                *m,
                "TAUNT"
                    | "DIVINE_SHIELD"
                    | "REBORN"
                    | "VENOMOUS"
                    | "POISONOUS"
                    | "WINDFURY"
                    | "STEALTH"
            )
        })
}

fn apply_logged_putricide_creations(
    state: &SideSnapshot,
    cards: &[Card],
    side: CombatSide,
    start_mode: StartMode,
    unsupported: &mut Vec<UnsupportedEffect>,
) {
    struct CarrierAudit {
        all_resolved: bool,
        unmodeled_parts: Vec<String>,
    }

    let mut by_carrier: std::collections::BTreeMap<String, CarrierAudit> =
        std::collections::BTreeMap::new();
    let dbf_card = |dbf: i64| -> Option<&Card> {
        let dbf = u32::try_from(dbf).ok()?;
        cards.iter().find(|c| c.dbf_id == dbf)
    };

    for minion in &state.minions {
        let carrier_name = minion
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
        for ench in &minion.enchantments {
            if ench.card_id.as_deref() != Some(PUTRICIDE_STITCH_ENCH) {
                continue;
            }
            let audit = by_carrier
                .entry(carrier_name.clone())
                .or_insert(CarrierAudit {
                    all_resolved: true,
                    unmodeled_parts: Vec::new(),
                });
            let part1 = ench
                .tag_i64("MODULAR_ENTITY_PART_1")
                .or_else(|| minion.tag_i64("MODULAR_ENTITY_PART_1"))
                .and_then(dbf_card);
            let part2 = ench
                .tag_i64("MODULAR_ENTITY_PART_2")
                .or_else(|| minion.tag_i64("MODULAR_ENTITY_PART_2"))
                .and_then(dbf_card);
            let (Some(p1), Some(p2)) = (part1, part2) else {
                audit.all_resolved = false;
                continue;
            };
            for part_card in [p1, p2] {
                if Some(part_card.id.as_str()) == minion.card_id.as_deref() {
                    continue;
                }
                if !putricide_part_already_in_carrier_tags(part_card, start_mode)
                    && !audit.unmodeled_parts.iter().any(|n| n == &part_card.name)
                {
                    audit.unmodeled_parts.push(part_card.name.clone());
                }
            }
        }
    }

    for (carrier_name, audit) in by_carrier {
        if audit.all_resolved && audit.unmodeled_parts.is_empty() {
            unsupported.retain(|effect| {
                !(effect.side == Some(side)
                    && effect.source == EffectSource::MinionEnchantment
                    && effect.card_id.as_deref() == Some(PUTRICIDE_STITCH_ENCH)
                    && effect.carrier.as_deref() == Some(carrier_name.as_str()))
            });
        } else {
            let detail = if !audit.unmodeled_parts.is_empty() {
                format!(
                    "Stitched combat effect from {} is not modeled",
                    audit.unmodeled_parts.join(", ")
                )
            } else {
                "Putricide's Creation stitched effect (modular parts not logged)".to_owned()
            };
            for effect in unsupported.iter_mut() {
                if effect.side == Some(side)
                    && effect.source == EffectSource::MinionEnchantment
                    && effect.card_id.as_deref() == Some(PUTRICIDE_STITCH_ENCH)
                    && effect.carrier.as_deref() == Some(carrier_name.as_str())
                {
                    effect.name = "Putricide's Creation".into();
                    effect.detail = detail.clone();
                }
            }
        }
    }
}

fn apply_logged_cunning_deathrattles(
    state: &SideSnapshot,
    cards: &[Card],
    side: CombatSide,
    unsupported: &mut Vec<UnsupportedEffect>,
) {
    struct CarrierAudit {
        all_resolved: bool,
        unmodeled_parts: Vec<String>,
    }

    let mut by_carrier: std::collections::BTreeMap<String, CarrierAudit> =
        std::collections::BTreeMap::new();
    for minion in &state.minions {
        let carrier_name = minion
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
        for ench in &minion.enchantments {
            if ench.card_id.as_deref() != Some(effects::CUNNING_DR_ENCH) {
                continue;
            }
            let audit = by_carrier
                .entry(carrier_name.clone())
                .or_insert(CarrierAudit {
                    all_resolved: true,
                    unmodeled_parts: Vec::new(),
                });
            match effects::resolve_cunning_deathrattle(ench, cards) {
                Some((_, Some(_))) => {}
                Some((copied_card, None)) => {
                    if !audit.unmodeled_parts.iter().any(|n| n == &copied_card.name) {
                        audit.unmodeled_parts.push(copied_card.name.clone());
                    }
                }
                None => {
                    audit.all_resolved = false;
                }
            }
        }
    }

    for (carrier_name, audit) in by_carrier {
        if audit.all_resolved && audit.unmodeled_parts.is_empty() {
            unsupported.retain(|effect| {
                !(effect.side == Some(side)
                    && effect.source == EffectSource::MinionEnchantment
                    && effect.card_id.as_deref() == Some(effects::CUNNING_DR_ENCH)
                    && effect.carrier.as_deref() == Some(carrier_name.as_str()))
            });
        } else {
            let detail = if !audit.unmodeled_parts.is_empty() {
                format!(
                    "Copied Deathrattle from {} is not modeled",
                    audit.unmodeled_parts.join(", ")
                )
            } else {
                "Cunning copied Deathrattle target not logged".to_owned()
            };
            for effect in unsupported.iter_mut() {
                if effect.side == Some(side)
                    && effect.source == EffectSource::MinionEnchantment
                    && effect.card_id.as_deref() == Some(effects::CUNNING_DR_ENCH)
                    && effect.carrier.as_deref() == Some(carrier_name.as_str())
                {
                    effect.detail = detail.clone();
                }
            }
        }
    }
}

fn apply_logged_fading_reflection_deathrattles(
    state: &SideSnapshot,
    cards: &[Card],
    side: CombatSide,
    unsupported: &mut Vec<UnsupportedEffect>,
) {
    let mut by_carrier: std::collections::BTreeMap<(String, &'static str), bool> =
        std::collections::BTreeMap::new();
    for minion in &state.minions {
        let carrier_name = minion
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
        for ench in &minion.enchantments {
            let ench_id = match ench.card_id.as_deref() {
                Some(effects::FADING_REFLECTION_ENCH) => effects::FADING_REFLECTION_ENCH,
                Some(effects::FADING_REFLECTION_GOLDEN_ENCH) => {
                    effects::FADING_REFLECTION_GOLDEN_ENCH
                }
                _ => continue,
            };
            let resolved =
                effects::resolve_fading_reflection_deathrattle(Some(minion), ench, cards).is_some();
            let entry = by_carrier
                .entry((carrier_name.clone(), ench_id))
                .or_insert(true);
            *entry &= resolved;
        }
    }

    for ((carrier_name, ench_id), all_resolved) in by_carrier {
        if all_resolved {
            unsupported.retain(|effect| {
                !(effect.side == Some(side)
                    && effect.source == EffectSource::MinionEnchantment
                    && effect.card_id.as_deref() == Some(ench_id)
                    && effect.carrier.as_deref() == Some(carrier_name.as_str()))
            });
        } else {
            for effect in unsupported.iter_mut() {
                if effect.side == Some(side)
                    && effect.source == EffectSource::MinionEnchantment
                    && effect.card_id.as_deref() == Some(ench_id)
                    && effect.carrier.as_deref() == Some(carrier_name.as_str())
                {
                    effect.detail = "Fading Reflection target minion not logged".to_owned();
                }
            }
        }
    }
}

fn resolve_fighter(mut fighter: Fighter, has_snapshot: bool) -> Fighter {
    if has_snapshot {
        // In a full snapshot, Hearthstone creates BG26_159pe / BG25_008pe only once
        // Blood Gems have been buffed or an Eternal Knight has died.
        fighter.blood_gem.get_or_insert_default();
        fighter.eternal_knight_deaths.get_or_insert(0);
    }
    fighter
}

fn apply_logged_lock_and_load(
    state: &SideSnapshot,
    cards: &[Card],
    side: CombatSide,
    side_fighter: Fighter,
    warband: &mut Warband,
    start_mode: StartMode,
    unsupported: &mut Vec<UnsupportedEffect>,
) {
    let is_lock_and_load = |effect: &UnsupportedEffect| {
        effect.side == Some(side)
            && effect.source == EffectSource::HeroPower
            && effect.card_id.as_deref() == Some(LOCK_AND_LOAD)
    };
    for power in &state.hero_powers {
        if power.card_id.as_deref() == Some(crate::rules::hero_powers::RAPID_REANIMATION) {
            if start_mode == StartMode::FirstAttackSnapshot
                && warband.minions.len() == crate::MAX_BOARD_SIZE
                && let Some(target_id) = power.script_entity(1)
                && !state.minions.iter().any(|minion| {
                    minion.entity_id == target_id
                        || minion.copied_from_entity_id() == Some(target_id)
                })
                && let Some(entity) = state.entity_by_id(target_id)
                && power.entity_id != 0
                && entity.tag_i64("CREATOR") == Some(i64::from(power.entity_id))
                && let Some(minion) =
                    entity_to_minion(entity, cards, side_fighter, warband.effects.season_15)
            {
                let saved_idx = warband.saved_units.len() as u8;
                warband.saved_units.push(minion);
                warband
                    .space_queue
                    .push(SpaceSummon::SavedExactCopy { saved_idx });
            }
            continue;
        }
        if power.card_id.as_deref() != Some(LOCK_AND_LOAD) {
            continue;
        }
        let target_id = power.script_entity(1);
        let already_fired = match start_mode {
            StartMode::PreCombat => power.script_num(1) == Some(0),
            StartMode::FirstAttackSnapshot => {
                power.script_num(1) != Some(1)
                    || warband.minions.len() < crate::MAX_BOARD_SIZE
                    || target_id.is_some_and(|id| {
                        state
                            .minions
                            .iter()
                            .any(|minion| minion.copied_from_entity_id() == Some(id))
                    })
            }
        };
        if already_fired {
            unsupported.retain(|effect| !is_lock_and_load(effect));
            continue;
        }
        let stored_entity = target_id.and_then(|id| state.entity_by_id(id)).or_else(|| {
            (power.entity_id != 0).then(|| {
                state.other.iter().find(|entity| {
                    entity.tag_i64("CREATOR") == Some(i64::from(power.entity_id))
                        && entity.card_id.is_some()
                })
            })?
        });
        if let Some(entity) = stored_entity
            && let Some(minion) =
                entity_to_minion(entity, cards, side_fighter, warband.effects.season_15)
        {
            let saved_idx = warband.saved_units.len() as u8;
            warband.saved_units.push(minion);
            warband
                .space_queue
                .push(SpaceSummon::LockAndLoadSaved { saved_idx });
            unsupported.retain(|effect| !is_lock_and_load(effect));
            continue;
        }
        let detail = match start_mode {
            StartMode::PreCombat => {
                "Pre-combat Lock and Load stored minion entity is missing from the snapshot"
            }
            StartMode::FirstAttackSnapshot => {
                "Stored Lock and Load minion entity is missing from the first-attack snapshot"
            }
        };
        if let Some(warning) = unsupported
            .iter_mut()
            .find(|effect| is_lock_and_load(effect))
        {
            warning.detail = detail.into();
        } else {
            unsupported.push(UnsupportedEffect {
                side: Some(side),
                source: EffectSource::HeroPower,
                card_id: Some(LOCK_AND_LOAD.into()),
                name: "Lock and Load".into(),
                carrier: None,
                detail: detail.into(),
                count: 1,
            });
        }
    }
}

fn collect_coverage_warnings(
    side: CombatSide,
    board: &[ObservedMinion<'_>],
    logged_board: &[bg_state_engine::Minion],
    setup: &bg_state_engine::CombatSetup,
    check_opener: bool,
    coverage_warnings: &mut Vec<CoverageWarning>,
) {
    let unknown_tribes = board.iter().any(|unit| !unit.card_known);
    // Local change: a board that fights again in Duos may go on in the middle.
    let check_opener = check_opener && setup.attacked == [0; 2];
    let unexpected_opener = (check_opener && !setup.first_attacker_is_immediate)
        .then_some(setup.first_attacker_position)
        .flatten()
        .filter(|&position| {
            setup.first_attacker == Some(side)
                && board
                    .iter()
                    .zip(logged_board)
                    .find(|(unit, _)| unit.stats.attack > 0)
                    .is_none_or(|(unit, minion)| {
                        minion.position != position
                            && !matches!(unit.name, "Heroic Broodmother" | "Underrot Spawn")
                    })
                && !board
                    .iter()
                    .zip(logged_board)
                    .find(|(_, minion)| minion.position == position)
                    .is_some_and(|(unit, _)| matches!(unit.name, "Heroic Broodmother"))
        });
    for (unit, minion) in board.iter().zip(logged_board) {
        let mut effects = unit.unmodeled_effects.clone();
        if unexpected_opener == Some(minion.position) {
            effects.push("Logged opening attack differs from regular attack order".into());
        }
        let tribe_dependent = matches!(
            unit.stats.rally,
            Some(crate::RallyEffect::GrantMurlocsVenomous { .. })
        ) || matches!(
            unit.stats
                .deathrattle
                .as_ref()
                .and_then(|effect| effect.friendly_effect),
            Some(
                crate::FriendlyDeathrattle::BuffUndead { .. }
                    | crate::FriendlyDeathrattle::GrantKeyword { .. }
                    | crate::FriendlyDeathrattle::ImproveUndeadAttack { .. }
                    | crate::FriendlyDeathrattle::BuffRandomTribe { .. }
            )
        );
        if tribe_dependent && unknown_tribes {
            effects.push("Friendly minion types unavailable".into());
        }
        if !unit.card_known || !effects.is_empty() {
            coverage_warnings.push(CoverageWarning {
                side,
                minion: unit.name.into(),
                card_id: minion.card_id.clone(),
                catalog_entry_missing: !unit.card_known,
                unmodeled_effects: effects,
            });
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_side_snapshot_common(
    state: &SideSnapshot,
    bg_turn: Option<i64>,
    cards: &[Card],
    side: CombatSide,
    side_fighter: Fighter,
    warband: &mut Warband,
    start_mode: StartMode,
    unsupported: &mut Vec<UnsupportedEffect>,
) {
    apply_logged_tentacular(state, side, warband, unsupported);
    apply_logged_broodmother(state, side, unsupported);
    apply_logged_putricide_creations(state, cards, side, start_mode, unsupported);
    apply_logged_cunning_deathrattles(state, cards, side, unsupported);
    apply_logged_fading_reflection_deathrattles(state, cards, side, unsupported);
    apply_logged_lock_and_load(
        state,
        cards,
        side,
        side_fighter,
        warband,
        start_mode,
        unsupported,
    );
    let (hand, has_hidden_hand) =
        hand_minions(state, cards, side_fighter, warband.effects.season_15);
    warband.hand = hand;
    let has_explicit_lockbox = state
        .hand
        .iter()
        .any(|e| e.card_id.as_deref() == Some("BG36_520t"));
    let has_inferred_hidden_lockbox = has_hidden_hand
        && state.minions.iter().any(|m| {
            matches!(
                m.card_id.as_deref(),
                Some("BG37_Giant_230" | "BG37_Giant_230_G" | "BG36_520" | "BG36_520_G")
            )
        });
    if has_explicit_lockbox || has_inferred_hidden_lockbox {
        warband.effects.has_lockbox = true;
    }
    if start_mode == StartMode::FirstAttackSnapshot
        && warband.minions.len() == crate::MAX_BOARD_SIZE
    {
        for power in &state.hero_powers {
            let Some(card_id) = power.card_id.as_deref() else {
                continue;
            };
            if matches!(card_id, "BG22_HERO_002p" | "BG22_HERO_003p")
                && crate::rules::hero_powers::unlock_ready(power, bg_turn)
                && state
                    .minions
                    .iter()
                    .all(|minion| minion.tag_i64("CREATOR") != Some(i64::from(power.entity_id)))
            {
                warband.space_queue.push(SpaceSummon::HighestStatCopy {
                    by_health: card_id == "BG22_HERO_003p",
                });
            }
        }
    }
    let mut diremuck_count = has_card(&state.other, DIREMUCK_ENCH)
        + state
            .player
            .as_ref()
            .map_or(0, |p| has_card(&p.enchantments, DIREMUCK_ENCH));
    let diremuck_from_minion = diremuck_count == 0 && start_mode == StartMode::FirstAttackSnapshot;
    if diremuck_from_minion && warband.minions.len() == crate::MAX_BOARD_SIZE {
        for minion in &state.minions {
            match minion.card_id.as_deref() {
                Some("BG27_556") => diremuck_count += 1,
                Some("BG27_556_G") => diremuck_count += 2,
                _ => {}
            }
        }
    }
    if diremuck_count > 0 {
        warband.effects.diremuck_summons = diremuck_count.min(7) as u8;
        let revealed_murlocs = warband
            .hand
            .iter()
            .filter(|m| {
                m.tribes.contains(&crate::Tribe::Murloc) || m.tribes.contains(&crate::Tribe::All)
            })
            .count();
        if !has_hidden_hand || revealed_murlocs >= diremuck_count {
            unsupported.retain(|effect| {
                !(effect.side == Some(side) && effect.card_id.as_deref() == Some(DIREMUCK_ENCH))
            });
        } else if diremuck_from_minion {
            push_unsupported(
                unsupported,
                UnsupportedEffect {
                    side: Some(side),
                    source: EffectSource::Minion,
                    card_id: Some("BG27_556".into()),
                    name: "Diremuck Forager".into(),
                    carrier: None,
                    detail: "Opponent hand cards are hidden".into(),
                    count: 1,
                },
            );
        } else {
            for effect in unsupported.iter_mut() {
                if effect.side == Some(side) && effect.card_id.as_deref() == Some(DIREMUCK_ENCH) {
                    effect.detail = "Opponent hand cards are hidden".into();
                }
            }
        }
    }
    if has_hidden_hand
        && let Some(murloc_only) = warband.minions.iter().find_map(|m| {
            match m.deathrattle.as_ref().and_then(|dr| dr.friendly_effect) {
                Some(crate::FriendlyDeathrattle::SummonHighestHealthFromHand {
                    murloc_only,
                    ..
                }) => Some(murloc_only),
                _ => None,
            }
        })
    {
        push_unsupported(
            unsupported,
            UnsupportedEffect {
                side: Some(side),
                source: EffectSource::Minion,
                card_id: Some(
                    if murloc_only {
                        "BG26_350"
                    } else {
                        "BG21_HERO_030t"
                    }
                    .into(),
                ),
                name: if murloc_only {
                    "Bassgill"
                } else {
                    "Sneed's New Shredder"
                }
                .into(),
                carrier: None,
                detail: "Opponent hand cards are hidden".into(),
                count: 1,
            },
        );
    }
    if warband.effects.overflowed {
        push_unsupported(
            unsupported,
            UnsupportedEffect {
                side: Some(side),
                source: EffectSource::PlayerEffect,
                card_id: None,
                name: "Combat effects capacity".into(),
                carrier: None,
                detail:
                    "Active side effects exceeded fixed simulation buffer; excess effects were omitted"
                        .into(),
                count: 1,
            },
        );
    }
}

fn side_tavern_spell_bonus(side: Option<&SideSnapshot>) -> (u16, u16) {
    let Some(side) = side else {
        return (0, 0);
    };
    let mut atk = 0_u16;
    let mut hp = 0_u16;
    for ench in ["BG31_830pe", "BG32_861pe"] {
        if let Some((a, h)) = side.player_counter_pair(ench) {
            atk = atk.saturating_add(u16::try_from(a).unwrap_or(u16::MAX));
            hp = hp.saturating_add(u16::try_from(h).unwrap_or(u16::MAX));
        }
    }
    // Local change: not every source of the bonus has an enchantment that is known here, but the
    // game also logs the sum for each side.
    let logged = |tag| {
        let value = side.player_or_transfer_tag_i64(tag).unwrap_or(0).max(0);
        u16::try_from(value).unwrap_or(u16::MAX)
    };
    (
        atk.max(logged("TAVERN_SPELL_ATTACK_INCREASE")),
        hp.max(logged("TAVERN_SPELL_HEALTH_INCREASE")),
    )
}

fn side_persistent_beast_aura(side: Option<&SideSnapshot>) -> (i32, i32) {
    let Some(side) = side else {
        return (0, 0);
    };
    let mut atk = 0_i32;
    let mut hp = 0_i32;
    if let Some((a, h)) = side.player_counter_pair("BG34_Giant_362pe") {
        atk = i32::try_from(a).unwrap_or(i32::MAX);
        hp = i32::try_from(h).unwrap_or(i32::MAX);
    }
    if atk == 0 && hp == 0 {
        for effect in side
            .minions
            .iter()
            .flat_map(|entity| &entity.enchantments)
            .filter(|effect| effect.card_id.as_deref() == Some("BG34_Giant_362e2"))
        {
            let a = effect
                .script_num(1)
                .and_then(|val| i32::try_from(val).ok())
                .unwrap_or(0);
            let h = effect
                .script_num(2)
                .and_then(|val| i32::try_from(val).ok())
                .unwrap_or(0);
            if a > atk {
                atk = a;
            }
            if h > hp {
                hp = h;
            }
        }
    }
    (atk, hp)
}

fn side_hummingbird_attack_first_attack(side: Option<&SideSnapshot>) -> i32 {
    let Some(side) = side else {
        return 0;
    };
    let mut atk: i32 = side
        .player
        .iter()
        .flat_map(|player| &player.enchantments)
        .filter(|effect| effect.card_id.as_deref() == Some("BG26_805pe"))
        .map(|effect| {
            effect
                .script_num(1)
                .and_then(|val| i32::try_from(val).ok())
                .filter(|&val| val > 0)
                .unwrap_or(1)
        })
        .fold(0_i32, i32::saturating_add);
    if atk == 0 {
        for entity in &side.minions {
            match entity.card_id.as_deref() {
                Some("BG26_805") => atk = atk.saturating_add(1),
                Some("BG26_805_G") => atk = atk.saturating_add(2),
                _ => {}
            }
        }
    }
    if atk == 0 {
        atk = side
            .minions
            .iter()
            .flat_map(|entity| &entity.enchantments)
            .filter(|effect| effect.card_id.as_deref() == Some("BG26_805e"))
            .filter_map(|effect| effect.tag_i64("ATK").or_else(|| effect.script_num(1)))
            .filter_map(|val| i32::try_from(val).ok())
            .filter(|&val| val > 0)
            .max()
            .unwrap_or(0);
    }
    atk
}

#[cfg(test)]
fn side_beast_aura_first_attack(side: Option<&SideSnapshot>) -> (i32, i32) {
    let (base_atk, base_hp) = side_persistent_beast_aura(side);
    (
        base_atk.saturating_add(side_hummingbird_attack_first_attack(side)),
        base_hp,
    )
}

#[allow(clippy::too_many_arguments)]
fn build_warband(
    fighter: Fighter,
    units: Vec<ObservedMinion<'_>>,
    hs_build: u32,
    snapshot: Option<&bg_state_engine::CombatSnapshot>,
    side: CombatSide,
    allow_frozen_deity: bool,
    start_mode: StartMode,
    teammate_minions: Vec<crate::Minion>,
    lenient: bool,
    lenient_warnings: &mut Vec<UnsupportedEffect>,
) -> Result<Warband> {
    let side_snap = snapshot.map(|snapshot| match side {
        CombatSide::Friendly => &snapshot.friendly,
        CombatSide::Opposing => &snapshot.opposing,
    });
    let deity = side_snap.and_then(|state| {
        if allow_frozen_deity {
            secret_deity_raw(state).ok().flatten()
        } else {
            secret_deity(state).ok().flatten()
        }
    });
    let tavern_tier = match fighter.tavern_tier.filter(|tier| (1..=7).contains(tier)) {
        Some(tier) => tier,
        None if lenient => {
            lenient_warnings.push(UnsupportedEffect {
                side: Some(side),
                source: EffectSource::Hero,
                card_id: None,
                name: "Hero Tavern Tier".into(),
                carrier: None,
                detail: "Hero Tavern Tier missing from log; defaulted to 1".into(),
                count: 1,
            });
            1
        }
        None => anyhow::bail!("One or both hero Tavern Tiers are missing from the log."),
    };
    let hero_health = match fighter.effective_health.filter(|&hp| hp > 0) {
        Some(hp) => hp,
        None if lenient => {
            lenient_warnings.push(UnsupportedEffect {
                side: Some(side),
                source: EffectSource::Hero,
                card_id: None,
                name: "Hero Health".into(),
                carrier: None,
                detail: "Hero Health and Armor totals missing from log; defaulted to 30".into(),
                count: 1,
            });
            30
        }
        None => anyhow::bail!("One or both hero Health and Armor totals are missing from the log."),
    };
    let mut effects = snapshot.map_or_else(CombatEffects::default, |snapshot| {
        combat_effects(snapshot, side_snap.unwrap())
    });
    effects.season_15 = bg_state_engine::decisions::is_season_15_build(hs_build);
    let mut beast_aura = side_persistent_beast_aura(side_snap);
    if start_mode == StartMode::FirstAttackSnapshot {
        let hummingbird_atk = side_hummingbird_attack_first_attack(side_snap);
        if hummingbird_atk > 0 {
            if effects.season_15 {
                effects.combat_aura.all_attack = effects
                    .combat_aura
                    .all_attack
                    .saturating_add(hummingbird_atk);
            } else {
                beast_aura.0 = beast_aura.0.saturating_add(hummingbird_atk);
            }
        }
    }

    Ok(Warband {
        deity,
        effects,
        blood_gem: fighter.blood_gem.unwrap_or_default(),
        undead_attack_bonus: fighter.undead_attack_bonus.unwrap_or_default(),
        beetle_bonus: side_beetle_bonus(fighter, side_snap),
        tasty_lobster_level: side_tasty_lobster_level(side_snap),
        deathrattles_triggered: side_deathrattles_triggered(side_snap),
        automaton_count: fighter
            .automatons_summoned
            .or_else(|| side_snap.and_then(|s| s.automatons_summoned()))
            .unwrap_or_default(),
        spells_cast_this_game: fighter
            .spells_cast_this_game
            .or_else(|| side_snap.and_then(|s| s.spells_cast_this_game()))
            .unwrap_or_default(),
        tavern_spells_cast_this_game: fighter
            .tavern_spells_cast_this_game
            .or_else(|| side_snap.and_then(|s| s.tavern_spells_cast_this_game()))
            .unwrap_or_default(),
        discarded_this_game: fighter
            .discards_this_game
            .or_else(|| side_snap.and_then(|s| s.discards_this_game()))
            .unwrap_or_default(),
        whelps_summoned: fighter
            .whelps_summoned
            .or_else(|| side_snap.and_then(|s| s.whelps_summoned()))
            .unwrap_or_default(),
        sanlayn_scribe_deaths: fighter
            .sanlayn_scribe_deaths
            .or_else(|| side_snap.and_then(|s| s.sanlayn_scribe_deaths()))
            .unwrap_or_default(),
        elementals_played: side_snap
            .and_then(|s| s.elementals_played_this_game())
            .unwrap_or_default(),
        tavern_spell_bonus: side_tavern_spell_bonus(side_snap),
        eternal_knight_bonus: side_snap
            .and_then(|s| s.player_counter_pair("BG36_MagicItem_216pe"))
            .map_or((0, 0), |(a, h)| {
                (
                    i32::try_from(a).unwrap_or(i32::MAX),
                    i32::try_from(h).unwrap_or(i32::MAX),
                )
            }),
        beast_aura,
        whelp_bonus: side_snap
            .and_then(|s| s.burgeoning_whelp_bonus())
            .map_or((0, 0), |(a, h)| {
                (
                    i32::try_from(a).unwrap_or(i32::MAX),
                    i32::try_from(h).unwrap_or(i32::MAX),
                )
            }),
        teammate_minions,
        tavern_tier,
        hero_health,
        minions: units.into_iter().map(|unit| unit.stats).collect(),
        ..Default::default()
    })
}

fn decode_teammate_minions(teammate: Option<&Teammate>, cards: &[Card]) -> Vec<crate::Minion> {
    let Some(tm) = teammate else {
        return Vec::new();
    };
    if tm.friendly.is_empty() {
        return Vec::new();
    }
    let fighter = resolve_fighter(tm.fighter.unwrap_or_default(), tm.snapshot.is_some());
    let snap_minions = tm.snapshot.as_ref().map(|s| s.minions.as_slice());
    board_minions_with_carrier(&tm.friendly, cards, fighter, None, snap_minions)
        .map(|units| units.into_iter().map(|unit| unit.stats).collect())
        .unwrap_or_default()
}

struct PreparedObserved {
    scenario: Scenario,
    first_attacker: Option<usize>,
    cards_absent_from_catalog: usize,
    minions_with_unmodeled_effects: usize,
    coverage_warnings: Vec<CoverageWarning>,
    unsupported_effects: Vec<UnsupportedEffect>,
}

pub fn scenario_from_combat(
    combat: &Combat,
    cards: &[Card],
    start_mode: StartMode,
) -> Result<Scenario> {
    let prepared = match start_mode {
        StartMode::PreCombat => build_start_scenario(combat, None, cards)?,
        StartMode::FirstAttackSnapshot => build_snapshot_scenario(combat, None, cards)?,
    };
    Ok(prepared.scenario)
}

pub fn is_partial_opening_only(combat: &Combat, cards: &[Card]) -> bool {
    if combat.start.is_none() {
        return true;
    }
    match (
        build_start_scenario(combat, None, cards),
        build_snapshot_scenario(combat, None, cards),
    ) {
        (Err(_), Ok(_)) => true,
        (Ok(start), Ok(snapshot)) => {
            snapshot.unsupported_effects.len() < start.unsupported_effects.len()
        }
        _ => false,
    }
}

pub fn estimate_for_overlay_with_teammate(
    combat: &Combat,
    teammate: Option<&Teammate>,
    cards: &[Card],
    settings: Settings,
) -> Result<(StartMode, Estimate)> {
    let (mode, prepared) = if combat.start.is_some() {
        match (
            build_start_scenario_impl(combat, teammate, cards, false),
            build_snapshot_scenario_impl(combat, teammate, cards, false),
        ) {
            (Ok(start), Ok(snapshot))
                if snapshot.unsupported_effects.len() < start.unsupported_effects.len() =>
            {
                (StartMode::FirstAttackSnapshot, snapshot)
            }
            (Ok(start), _) => (StartMode::PreCombat, start),
            (Err(_), Ok(snapshot)) => (StartMode::FirstAttackSnapshot, snapshot),
            (Err(_), Err(_)) => {
                match (
                    build_start_scenario_impl(combat, teammate, cards, true),
                    build_snapshot_scenario_impl(combat, teammate, cards, true),
                ) {
                    (Ok(start), Ok(snapshot))
                        if snapshot.unsupported_effects.len() < start.unsupported_effects.len() =>
                    {
                        (StartMode::FirstAttackSnapshot, snapshot)
                    }
                    (Ok(start), _) => (StartMode::PreCombat, start),
                    (Err(_), Ok(snapshot)) => (StartMode::FirstAttackSnapshot, snapshot),
                    (Err(start_err), Err(_)) => return Err(start_err),
                }
            }
        }
    } else {
        let prepared = build_snapshot_scenario_impl(combat, teammate, cards, false)
            .or_else(|_| build_snapshot_scenario_impl(combat, teammate, cards, true))?;
        (StartMode::FirstAttackSnapshot, prepared)
    };
    let simulation = crate::simulate_solo(&prepared.scenario, settings, None, mode)?;
    Ok((
        mode,
        Estimate {
            simulation,
            cards_absent_from_catalog: prepared.cards_absent_from_catalog,
            minions_with_unmodeled_effects: prepared.minions_with_unmodeled_effects,
            coverage_warnings: prepared.coverage_warnings,
            unsupported_effects: prepared.unsupported_effects,
        },
    ))
}

pub fn estimate(combat: &Combat, cards: &[Card], settings: Settings) -> Result<Estimate> {
    estimate_with_teammate(combat, None, cards, settings)
}

pub fn estimate_with_teammate(
    combat: &Combat,
    teammate: Option<&Teammate>,
    cards: &[Card],
    settings: Settings,
) -> Result<Estimate> {
    let prepared = build_snapshot_scenario(combat, teammate, cards)?;
    let simulation = crate::simulate_solo(
        &prepared.scenario,
        settings,
        prepared.first_attacker,
        StartMode::FirstAttackSnapshot,
    )?;
    Ok(Estimate {
        simulation,
        cards_absent_from_catalog: prepared.cards_absent_from_catalog,
        minions_with_unmodeled_effects: prepared.minions_with_unmodeled_effects,
        coverage_warnings: prepared.coverage_warnings,
        unsupported_effects: prepared.unsupported_effects,
    })
}

fn resolve_minion_tiers<'a>(
    friendly: &mut [ObservedMinion<'a>],
    opposing: &mut [ObservedMinion<'a>],
    lenient: bool,
) -> Result<()> {
    if !lenient {
        ensure!(
            friendly
                .iter()
                .chain(opposing.iter())
                .all(|unit| unit.tier.is_some()),
            "The log and card catalog are missing one or more minion tiers."
        );
        return Ok(());
    }
    for unit in friendly.iter_mut().chain(opposing.iter_mut()) {
        if unit.tier.is_none() {
            unit.tier = Some(1);
            unit.stats.tier = 1;
            if unit.card_known {
                unit.unmodeled_effects
                    .push("Minion tier missing from log and catalog; defaulted to 1".into());
            }
        }
    }
    Ok(())
}

fn resolve_damage_cap(
    raw: Option<DamageCap>,
    snapshot: Option<&bg_state_engine::CombatSnapshot>,
    lenient: bool,
    lenient_warnings: &mut Vec<UnsupportedEffect>,
) -> Result<Option<u8>> {
    let base = match raw {
        Some(DamageCap::Uncapped) => None,
        Some(DamageCap::Capped(cap)) => Some(cap),
        None if lenient => {
            lenient_warnings.push(UnsupportedEffect {
                side: None,
                source: EffectSource::Other,
                card_id: None,
                name: "Damage cap".into(),
                carrier: None,
                detail: "Combat damage cap missing from log; defaulted to uncapped".into(),
                count: 1,
            });
            None
        }
        None => anyhow::bail!("The damage cap is missing from the log."),
    };
    Ok(snapshot
        .and_then(quest_rewards::damage_cap_override)
        .or(base))
}

fn build_snapshot_scenario(
    combat: &Combat,
    teammate: Option<&Teammate>,
    cards: &[Card],
) -> Result<PreparedObserved> {
    build_snapshot_scenario_impl(combat, teammate, cards, false)
}

fn build_snapshot_scenario_impl(
    combat: &Combat,
    teammate: Option<&Teammate>,
    cards: &[Card],
    lenient: bool,
) -> Result<PreparedObserved> {
    let phylactery_slots = combat.snapshot.as_ref().map_or([None; 2], |snapshot| {
        [
            logged_phylactery_slot(&snapshot.friendly, &combat.friendly),
            logged_phylactery_slot(&snapshot.opposing, &combat.opposing),
        ]
    });
    let has_snapshot = combat.snapshot.is_some();
    let friendly_fighter = resolve_fighter(combat.setup.friendly, has_snapshot);
    let opposing_fighter = resolve_fighter(combat.setup.opposing, has_snapshot);
    let [friendly, opposing] = [
        (
            &combat.friendly,
            friendly_fighter,
            phylactery_slots[0],
            combat
                .snapshot
                .as_deref()
                .map(|s| s.friendly.minions.as_slice()),
        ),
        (
            &combat.opposing,
            opposing_fighter,
            phylactery_slots[1],
            combat
                .snapshot
                .as_deref()
                .map(|s| s.opposing.minions.as_slice()),
        ),
    ]
    .map(|(board, fighter, slot, snap_minions)| {
        let carrier = slot.map(|(slot, _)| board[usize::from(slot.get() - 1)].entity_id);
        board_minions_with_carrier(board, cards, fighter, carrier, snap_minions)
    });
    let (mut friendly, mut opposing) = (friendly?, opposing?);
    resolve_minion_tiers(&mut friendly, &mut opposing, lenient)?;
    if bg_state_engine::decisions::is_season_15_build(combat.setup.hs_build) {
        for unit in friendly.iter_mut().chain(&mut opposing) {
            unit.apply_season_15_card_rules();
        }
    }
    let minions = || friendly.iter().chain(&opposing);
    let cards_absent_from_catalog = minions().filter(|unit| !unit.card_known).count();
    let mut coverage_warnings = Vec::new();
    for (side, board, logged_board) in [
        (CombatSide::Friendly, &friendly, &combat.friendly),
        (CombatSide::Opposing, &opposing, &combat.opposing),
    ] {
        collect_coverage_warnings(
            side,
            board,
            logged_board,
            &combat.setup,
            true,
            &mut coverage_warnings,
        );
    }
    let minions_with_unmodeled_effects = coverage_warnings
        .iter()
        .filter(|warning| !warning.unmodeled_effects.is_empty())
        .count();
    let mut lenient_warnings = Vec::new();
    let damage_cap = resolve_damage_cap(
        combat.setup.damage_cap,
        combat.snapshot.as_deref(),
        lenient,
        &mut lenient_warnings,
    )?;
    let deity_snap = combat.snapshot.as_deref().or_else(|| {
        combat
            .start
            .as_deref()
            .and_then(|start| start.snapshot.as_deref())
    });
    let teammate_minions = decode_teammate_minions(teammate, cards);
    let mut scenario = Scenario {
        friendly: {
            let mut wb = build_warband(
                friendly_fighter,
                friendly,
                combat.setup.hs_build,
                combat.snapshot.as_deref(),
                CombatSide::Friendly,
                false,
                StartMode::FirstAttackSnapshot,
                teammate_minions,
                lenient,
                &mut lenient_warnings,
            )?;
            if let Some(snap) = deity_snap {
                wb.deity = secret_deity(&snap.friendly).ok().flatten();
            }
            wb
        },
        opponent: {
            let mut fighter = opposing_fighter;
            // A ghost (an eliminated player's board) cannot take lethal damage, and its
            // hero sits at 0 Health. Give it a stand-in total so the fight still simulates.
            if is_ghost(combat) && fighter.effective_health.is_none_or(|hp| hp == 0) {
                fighter.effective_health = Some(GHOST_HEALTH);
            }
            let mut wb = build_warband(
                fighter,
                opposing,
                combat.setup.hs_build,
                combat.snapshot.as_deref(),
                CombatSide::Opposing,
                false,
                StartMode::FirstAttackSnapshot,
                Vec::new(),
                lenient,
                &mut lenient_warnings,
            )?;
            if let Some(snap) = deity_snap {
                wb.deity = secret_deity(&snap.opposing).ok().flatten();
            }
            wb
        },
        damage_cap,
    };
    // Local change: in Duos a board that fights again keeps its order of attack.
    [scenario.friendly.attacked, scenario.opponent.attacked] = combat.setup.attacked;
    let mut first_attacker = if combat.setup.first_attacker_is_immediate {
        None
    } else {
        combat.setup.first_attacker.map(|side| match side {
            CombatSide::Friendly => 0,
            CombatSide::Opposing => 1,
        })
    };
    let mut unsupported_effects = unsupported_effects(combat, &coverage_warnings);
    // Local change: the Aberrations that died before a Deity awoke are not logged with the fight.
    for (side, board) in [
        (CombatSide::Friendly, &combat.friendly),
        (CombatSide::Opposing, &combat.opposing),
    ] {
        let yshaarj = |minion: &&bg_state_engine::Minion| {
            matches!(minion.card_id.as_deref(), Some("BGFYM_011" | "BGFYM_011_G"))
        };
        if let Some(minion) = board.iter().find(yshaarj) {
            unsupported_effects.push(UnsupportedEffect {
                side: Some(side),
                source: EffectSource::Minion,
                card_id: minion.card_id.clone(),
                name: "Y'Shaarj".into(),
                carrier: None,
                detail: "The Aberrations that died earlier are not known".into(),
                count: 1,
            });
        }
    }
    let opening_only = opening_only_effects(combat, cards, &unsupported_effects);
    for (side, warband, slot) in [
        (
            CombatSide::Friendly,
            &mut scenario.friendly,
            phylactery_slots[0],
        ),
        (
            CombatSide::Opposing,
            &mut scenario.opponent,
            phylactery_slots[1],
        ),
    ] {
        if let Some(snapshot) = combat.snapshot.as_deref() {
            let state = match side {
                CombatSide::Friendly => &snapshot.friendly,
                CombatSide::Opposing => &snapshot.opposing,
            };
            let side_fighter = match side {
                CombatSide::Friendly => friendly_fighter,
                CombatSide::Opposing => opposing_fighter,
            };
            apply_side_snapshot_common(
                state,
                crate::rules::hero_powers::snapshot_bg_turn(snapshot),
                cards,
                side,
                side_fighter,
                warband,
                StartMode::FirstAttackSnapshot,
                &mut unsupported_effects,
            );
            if has_card(&state.trinkets, SOUL_FERMENTER) == 1
                && let Some(start) = combat.start.as_deref()
            {
                let (start_board, current_board, start_fighter, start_snap_minions) = match side {
                    CombatSide::Friendly => (
                        &start.friendly,
                        &combat.friendly,
                        resolve_fighter(start.setup.friendly, start.snapshot.is_some()),
                        start
                            .snapshot
                            .as_deref()
                            .map(|s| s.friendly.minions.as_slice()),
                    ),
                    CombatSide::Opposing => (
                        &start.opposing,
                        &combat.opposing,
                        resolve_fighter(start.setup.opposing, start.snapshot.is_some()),
                        start
                            .snapshot
                            .as_deref()
                            .map(|s| s.opposing.minions.as_slice()),
                    ),
                };
                let count = start_board.len().min(3);
                let destroyed = &start_board[..count];
                let all_destroyed = count > 0
                    && destroyed.iter().all(|minion| {
                        !current_board
                            .iter()
                            .any(|live| live.entity_id == minion.entity_id)
                    });
                if all_destroyed
                    && let Ok(reconstructed) = board_minions_with_carrier(
                        destroyed,
                        cards,
                        start_fighter,
                        None,
                        start_snap_minions,
                    )
                    && reconstructed
                        .iter()
                        .all(|unit| unit.card_known && unit.unmodeled_effects.is_empty())
                {
                    warband.soul_fermenter_minions =
                        reconstructed.into_iter().map(|unit| unit.stats).collect();
                    unsupported_effects.retain(|effect| {
                        !(effect.side == Some(side)
                            && effect.source == EffectSource::Trinket
                            && effect.card_id.as_deref() == Some(SOUL_FERMENTER))
                    });
                }
            }
            if warband.deity.is_none()
                && let Ok(Some(deity)) = secret_deity_raw(state)
                && deity.kind == DeityKind::YShaarj
                && deity.remaining < 4
                && let Some(start) = combat.start.as_deref()
            {
                let (start_board, current_board, start_fighter, start_state) = match side {
                    CombatSide::Friendly => (
                        &start.friendly,
                        &combat.friendly,
                        resolve_fighter(start.setup.friendly, start.snapshot.is_some()),
                        start.snapshot.as_deref().map(|s| &s.friendly),
                    ),
                    CombatSide::Opposing => (
                        &start.opposing,
                        &combat.opposing,
                        resolve_fighter(start.setup.opposing, start.snapshot.is_some()),
                        start.snapshot.as_deref().map(|s| &s.opposing),
                    ),
                };
                let start_snap_minions = start_state.map(|s| s.minions.as_slice());
                let start_remaining = start_state
                    .and_then(|s| secret_deity_raw(s).ok().flatten())
                    .map(|d| d.remaining);
                let frozen_ghost = side == CombatSide::Opposing
                    && is_ghost(combat)
                    && start_remaining.is_none_or(|sr| sr == deity.remaining)
                    && start_board.len() == current_board.len()
                    && start_board
                        .iter()
                        .zip(current_board)
                        .all(|(before, after)| before.entity_id == after.entity_id);
                let needed = if frozen_ghost {
                    0
                } else {
                    usize::from(start_remaining.unwrap_or(4).saturating_sub(deity.remaining))
                };
                let disappeared: Vec<_> = start_board
                    .iter()
                    .filter(|minion| {
                        !current_board
                            .iter()
                            .any(|live| live.entity_id == minion.entity_id)
                    })
                    .cloned()
                    .collect();
                if let Ok(reconstructed) = board_minions_with_carrier(
                    &disappeared,
                    cards,
                    start_fighter,
                    None,
                    start_snap_minions,
                ) {
                    let dead_aberrations: Vec<_> = reconstructed
                        .into_iter()
                        .filter(|unit| {
                            unit.card_known
                                && unit.unmodeled_effects.is_empty()
                                && (unit.stats.tribes.contains(&crate::Tribe::Aberration)
                                    || unit.stats.tribes.contains(&crate::Tribe::All))
                        })
                        .map(|unit| unit.stats)
                        .collect();
                    if dead_aberrations.len() == needed {
                        warband.pre_dead_aberrations = dead_aberrations;
                        warband.deity = Some(deity);
                        unsupported_effects.retain(|effect| {
                            !(effect.side == Some(side)
                                && effect.source == EffectSource::Secret
                                && effect.card_id.as_deref() == Some(SECRET_DEITY))
                        });
                    }
                }
            }
            reconstruct_start_carryover(
                combat,
                state,
                side,
                cards,
                warband,
                &mut unsupported_effects,
            );
        }
        if let Some((slot, damage_taken)) = slot {
            warband.effects.fragrant_phylactery =
                Some(FragrantPhylactery::EnchantedSlot { slot, damage_taken });
            unsupported_effects.retain(|effect| {
                let modelled = match (effect.source, effect.card_id.as_deref()) {
                    (EffectSource::HeroPower, Some(FRAGRANT_PHYLACTERY)) => true,
                    (EffectSource::MinionEnchantment, Some(id)) => {
                        IMPENDING_SACRIFICE.contains(&id)
                    }
                    _ => false,
                };
                effect.side != Some(side) || !modelled
            });
        }
    }
    for effect in opening_only {
        push_unsupported(&mut unsupported_effects, effect);
    }
    if let Some(opening) = verified_wingmen_start(combat)
        && let Some(start) = &combat.start
    {
        let (warband, logged) = match opening.side {
            CombatSide::Friendly => (&mut scenario.friendly, &start.friendly),
            CombatSide::Opposing => (&mut scenario.opponent, &start.opposing),
        };
        if !opening.enemy_empty {
            for (minion, before) in warband.minions.iter_mut().zip(logged) {
                minion.attack = before.attack.context("Missing pre-combat Attack")?;
                minion.health = before.health.context("Missing pre-combat Health")?;
            }
            warband.effects.wingmen = true;
            // An immediate strike doesn't establish the first regular attacker.
            first_attacker = None;
        }
        let is_wingmen = |effect: &UnsupportedEffect| {
            effect.side == Some(opening.side) && effect.card_id.as_deref() == Some(WINGMEN)
        };
        if opening.confirmed
            && unsupported_effects.iter().all(is_wingmen)
            && start
                .snapshot
                .as_deref()
                .is_some_and(|snapshot| !has_other_opening_effect(snapshot))
            && combat
                .snapshot
                .as_deref()
                .is_some_and(|snapshot| !has_other_opening_effect(snapshot))
        {
            unsupported_effects.retain(|effect| !is_wingmen(effect));
        } else if let Some(effect) = unsupported_effects
            .iter_mut()
            .find(|effect| is_wingmen(effect))
        {
            effect.detail = "Opening buff and attacks simulated from both snapshots; interaction order with other opening effects is unverified".into();
        } else {
            push_unsupported(
                &mut unsupported_effects,
                UnsupportedEffect {
                    side: Some(opening.side),
                    source: EffectSource::HeroPower,
                    card_id: Some(WINGMEN.into()),
                    name: "Wingmen".into(),
                    carrier: None,
                    detail: "Interaction order with other opening effects is unverified".into(),
                    count: 1,
                },
            );
        }
    } else if combat.setup.first_attack_wingmen_source.is_some()
        && !unsupported_effects
            .iter()
            .any(|effect| effect.card_id.as_deref() == Some(WINGMEN))
    {
        push_unsupported(
            &mut unsupported_effects,
            UnsupportedEffect {
                side: combat.setup.first_attacker,
                source: EffectSource::HeroPower,
                card_id: Some(WINGMEN.into()),
                name: "Wingmen".into(),
                carrier: None,
                detail: "Logged immediate attack without a verifiable opening board".into(),
                count: 1,
            },
        );
    }
    for warning in lenient_warnings {
        push_unsupported(&mut unsupported_effects, warning);
    }
    dedup_unsupported_effects(&mut unsupported_effects);
    Ok(PreparedObserved {
        scenario,
        first_attacker,
        cards_absent_from_catalog,
        minions_with_unmodeled_effects,
        coverage_warnings,
        unsupported_effects,
    })
}

pub fn estimate_from_start(
    combat: &Combat,
    cards: &[Card],
    settings: Settings,
) -> Result<Estimate> {
    estimate_from_start_with_teammate(combat, None, cards, settings)
}

pub fn estimate_from_start_with_teammate(
    combat: &Combat,
    teammate: Option<&Teammate>,
    cards: &[Card],
    settings: Settings,
) -> Result<Estimate> {
    let prepared = build_start_scenario(combat, teammate, cards)?;
    let simulation =
        crate::simulate_solo(&prepared.scenario, settings, None, StartMode::PreCombat)?;
    Ok(Estimate {
        simulation,
        cards_absent_from_catalog: prepared.cards_absent_from_catalog,
        minions_with_unmodeled_effects: prepared.minions_with_unmodeled_effects,
        coverage_warnings: prepared.coverage_warnings,
        unsupported_effects: prepared.unsupported_effects,
    })
}

fn build_start_scenario(
    combat: &Combat,
    teammate: Option<&Teammate>,
    cards: &[Card],
) -> Result<PreparedObserved> {
    build_start_scenario_impl(combat, teammate, cards, false)
}

fn build_start_scenario_impl(
    combat: &Combat,
    teammate: Option<&Teammate>,
    cards: &[Card],
    lenient: bool,
) -> Result<PreparedObserved> {
    let start = combat
        .start
        .as_deref()
        .context("No pre-combat start snapshot was recorded for this fight.")?;
    let has_snapshot = start.snapshot.is_some();
    let friendly_fighter = resolve_fighter(start.setup.friendly, has_snapshot);
    let opposing_fighter = resolve_fighter(start.setup.opposing, has_snapshot);
    let [friendly, opposing] = [
        (
            &start.friendly,
            friendly_fighter,
            start
                .snapshot
                .as_deref()
                .map(|s| s.friendly.minions.as_slice()),
        ),
        (
            &start.opposing,
            opposing_fighter,
            start
                .snapshot
                .as_deref()
                .map(|s| s.opposing.minions.as_slice()),
        ),
    ]
    .map(|(board, fighter, snap_minions)| {
        board_minions_with_mode(
            board,
            cards,
            fighter,
            None,
            snap_minions,
            StartMode::PreCombat,
        )
    });
    let (mut friendly, mut opposing) = (friendly?, opposing?);
    resolve_minion_tiers(&mut friendly, &mut opposing, lenient)?;
    if bg_state_engine::decisions::is_season_15_build(start.setup.hs_build) {
        for unit in friendly.iter_mut().chain(&mut opposing) {
            unit.apply_season_15_card_rules();
        }
    }
    let minions = || friendly.iter().chain(&opposing);
    let cards_absent_from_catalog = minions().filter(|unit| !unit.card_known).count();
    let mut coverage_warnings = Vec::new();
    for (side, board, logged_board) in [
        (CombatSide::Friendly, &friendly, &start.friendly),
        (CombatSide::Opposing, &opposing, &start.opposing),
    ] {
        collect_coverage_warnings(
            side,
            board,
            logged_board,
            &start.setup,
            false,
            &mut coverage_warnings,
        );
    }
    let minions_with_unmodeled_effects = coverage_warnings
        .iter()
        .filter(|warning| !warning.unmodeled_effects.is_empty())
        .count();
    let mut lenient_warnings = Vec::new();
    let damage_cap = resolve_damage_cap(
        start.setup.damage_cap,
        start.snapshot.as_deref(),
        lenient,
        &mut lenient_warnings,
    )?;
    let ghost = is_ghost(combat);
    let teammate_minions = decode_teammate_minions(teammate, cards);
    let mut scenario = Scenario {
        friendly: build_warband(
            friendly_fighter,
            friendly,
            start.setup.hs_build,
            start.snapshot.as_deref(),
            CombatSide::Friendly,
            false,
            StartMode::PreCombat,
            teammate_minions,
            lenient,
            &mut lenient_warnings,
        )?,
        opponent: {
            let mut fighter = opposing_fighter;
            if ghost && fighter.effective_health.is_none_or(|hp| hp == 0) {
                fighter.effective_health = Some(GHOST_HEALTH);
            }
            build_warband(
                fighter,
                opposing,
                start.setup.hs_build,
                start.snapshot.as_deref(),
                CombatSide::Opposing,
                ghost,
                StartMode::PreCombat,
                Vec::new(),
                lenient,
                &mut lenient_warnings,
            )?
        },
        damage_cap,
    };
    let mut unsupported_effects = unsupported_effects_for_snapshot(
        start.snapshot.as_deref(),
        &coverage_warnings,
        StartMode::PreCombat,
    );
    if let Some(snapshot) = start.snapshot.as_deref() {
        for (side, warband, state, side_fighter) in [
            (
                CombatSide::Friendly,
                &mut scenario.friendly,
                &snapshot.friendly,
                friendly_fighter,
            ),
            (
                CombatSide::Opposing,
                &mut scenario.opponent,
                &snapshot.opposing,
                opposing_fighter,
            ),
        ] {
            apply_side_snapshot_common(
                state,
                crate::rules::hero_powers::snapshot_bg_turn(snapshot),
                cards,
                side,
                side_fighter,
                warband,
                StartMode::PreCombat,
                &mut unsupported_effects,
            );
            if side == CombatSide::Opposing && ghost && warband.deity.is_some() {
                unsupported_effects.retain(|effect| {
                    !(effect.side == Some(side)
                        && effect.source == EffectSource::Secret
                        && effect.card_id.as_deref() == Some(SECRET_DEITY))
                });
            }
            if has_card(&state.hero_powers, WINGMEN) == 1 {
                warband.effects.wingmen = true;
                unsupported_effects.retain(|effect| {
                    !(effect.side == Some(side) && effect.card_id.as_deref() == Some(WINGMEN))
                });
            }
            if has_card(&state.hero_powers, FRAGRANT_PHYLACTERY) == 1 {
                warband.effects.fragrant_phylactery = Some(FragrantPhylactery::LowestAttack);
                unsupported_effects.retain(|effect| {
                    let modelled = matches!(
                        (effect.source, effect.card_id.as_deref()),
                        (EffectSource::HeroPower, Some(FRAGRANT_PHYLACTERY))
                    );
                    effect.side != Some(side) || !modelled
                });
            }
        }
    }
    for warning in lenient_warnings {
        push_unsupported(&mut unsupported_effects, warning);
    }
    dedup_unsupported_effects(&mut unsupported_effects);
    Ok(PreparedObserved {
        scenario,
        first_attacker: None,
        cards_absent_from_catalog,
        minions_with_unmodeled_effects,
        coverage_warnings,
        unsupported_effects,
    })
}

fn reconstruct_start_carryover(
    combat: &Combat,
    state: &SideSnapshot,
    side: CombatSide,
    cards: &[Card],
    warband: &mut Warband,
    unsupported_effects: &mut Vec<UnsupportedEffect>,
) {
    let Some(start) = combat.start.as_deref() else {
        return;
    };
    let (start_board, current_board, start_fighter, start_snap_minions) = match side {
        CombatSide::Friendly => (
            &start.friendly,
            &combat.friendly,
            resolve_fighter(start.setup.friendly, start.snapshot.is_some()),
            start
                .snapshot
                .as_deref()
                .map(|s| s.friendly.minions.as_slice()),
        ),
        CombatSide::Opposing => (
            &start.opposing,
            &combat.opposing,
            resolve_fighter(start.setup.opposing, start.snapshot.is_some()),
            start
                .snapshot
                .as_deref()
                .map(|s| s.opposing.minions.as_slice()),
        ),
    };
    // 1. Stitched Salvager: reconstruct destroyed start-of-combat neighbor(s).
    for (cur_idx, live) in current_board.iter().enumerate() {
        let Some(minion) = warband.minions.get_mut(cur_idx) else {
            break;
        };
        let is_salvager = matches!(
            minion
                .deathrattle
                .as_ref()
                .and_then(|dr| dr.friendly_effect),
            Some(crate::FriendlyDeathrattle::SalvagerResummon)
        );
        if !is_salvager || !minion.salvage_slots.is_empty() {
            continue;
        }
        let Some(s_idx) = start_board
            .iter()
            .position(|m| m.entity_id == live.entity_id)
        else {
            continue;
        };
        let golden = minion.golden;
        let candidates = [
            s_idx.checked_sub(1),
            (golden && s_idx + 1 < start_board.len()).then_some(s_idx + 1),
        ];
        for n_idx in candidates.into_iter().flatten() {
            let neighbor = &start_board[n_idx];
            if current_board
                .iter()
                .any(|m| m.entity_id == neighbor.entity_id)
            {
                continue;
            }
            if neighbor
                .card_id
                .as_deref()
                .is_some_and(crate::rules::cannot_be_salvaged)
            {
                continue;
            }
            if let Ok(mut decoded) = board_minions_with_carrier(
                std::slice::from_ref(neighbor),
                cards,
                start_fighter,
                None,
                start_snap_minions,
            ) && let Some(obs) = decoded.pop()
                && obs.card_known
            {
                let saved_idx = warband.saved_units.len() as u8;
                warband.saved_units.push(obs.stats);
                minion.salvage_slots.push(saved_idx);
            }
        }
    }
    // 2. Piloted Whirl-O-Tron (`BG21_HERO_030_Buddy_e`): copy leftmost Deathrattle(s) from start.
    for (cur_idx, live) in current_board.iter().enumerate() {
        let Some(minion) = warband.minions.get_mut(cur_idx) else {
            break;
        };
        let is_whirl = matches!(
            live.card_id.as_deref(),
            Some("BG21_HERO_030_Buddy" | "BG21_HERO_030_Buddy_G")
        );
        let snap_entity = state
            .minions
            .iter()
            .find(|entity| entity.entity_id == live.entity_id);
        let has_whirling_ench = snap_entity
            .is_some_and(|entity| has_card(&entity.enchantments, "BG21_HERO_030_Buddy_e") > 0)
            || has_card(&live.enchantments, "BG21_HERO_030_Buddy_e") > 0;
        if is_whirl && has_whirling_ench && minion.extra_deathrattles.is_empty() {
            let copies = if minion.golden { 2 } else { 1 };
            let mut copied = 0_u8;
            for s_minion in start_board {
                if copied >= 2 {
                    break;
                }
                if matches!(
                    s_minion.card_id.as_deref(),
                    Some("BG21_HERO_030_Buddy" | "BG21_HERO_030_Buddy_G")
                ) {
                    continue;
                }
                if let Ok(decoded) = board_minions_with_carrier(
                    std::slice::from_ref(s_minion),
                    cards,
                    start_fighter,
                    None,
                    start_snap_minions,
                ) && let Some(obs) = decoded.into_iter().next()
                {
                    let mut drs = Vec::new();
                    if let Some(dr) = obs.stats.deathrattle {
                        drs.push(dr);
                    }
                    drs.extend(obs.stats.extra_deathrattles);
                    if !drs.is_empty() {
                        copied += 1;
                        for _ in 0..copies {
                            minion.extra_deathrattles.extend(drs.iter().cloned());
                        }
                    }
                }
            }
            if copied > 0 {
                unsupported_effects.retain(|effect| {
                    !(effect.side == Some(side)
                        && effect.source == EffectSource::MinionEnchantment
                        && effect.card_id.as_deref() == Some("BG21_HERO_030_Buddy_e"))
                });
            }
        }
    }
    // 3. Full-board SpaceSummon preservation when board stayed 7 identical minions from start.
    let stayed_full_identical = start_board.len() == crate::MAX_BOARD_SIZE
        && current_board.len() == crate::MAX_BOARD_SIZE
        && start_board
            .iter()
            .zip(current_board)
            .all(|(before, after)| before.entity_id == after.entity_id);
    if stayed_full_identical {
        let mut automaton_extra = 0_u32;
        for trinket in &state.trinkets {
            match trinket.card_id.as_deref() {
                Some("BG30_MagicItem_303") => {
                    let prior = warband.automaton_count.saturating_add(automaton_extra);
                    automaton_extra = automaton_extra.saturating_add(1);
                    let atk = i32::try_from(prior.saturating_mul(4)).unwrap_or(i32::MAX);
                    let hp = i32::try_from(prior.saturating_mul(2)).unwrap_or(i32::MAX);
                    warband
                        .space_queue
                        .push(SpaceSummon::AncestralAutomaton { bonus: (atk, hp) });
                }
                Some("BG32_MagicItem_960") if !warband.hand.is_empty() => {
                    if let Some((idx, _)) = warband
                        .hand
                        .iter()
                        .enumerate()
                        .max_by_key(|(_, u)| u.health)
                    {
                        let mut unit = warband.hand.remove(idx);
                        unit.attack = unit.attack.saturating_add(4);
                        unit.health = unit.health.saturating_add(4);
                        let saved_idx = warband.saved_units.len() as u8;
                        warband.saved_units.push(unit);
                        warband
                            .space_queue
                            .push(SpaceSummon::SavedExactCopy { saved_idx });
                    }
                }
                _ => {}
            }
        }
    }
}

fn combat_effects_active(effects: &CombatEffects) -> bool {
    let CombatEffects {
        season_15,
        blessed_or_blighted,
        anomalous_twin,
        wingmen,
        fragrant_phylactery,
        tentacular,
        extra_deathrattle_triggers,
        extra_battlecry_triggers,
        extra_rally_triggers,
        attack_per_kill,
        sprout,
        deathly_phylactery_charges,
        slamma_sticker_count,
        boon_of_beetles,
        lionfish_portrait_count,
        jar_o_gems_count,
        diremuck_summons,
        soc_extra_triggers,
        first_soc_extra_triggers,
        start_effects,
        start_effect_phases,
        start_effects_len,
        combat_aura,
        belcher_portrait_bonus,
        tiger_carving_bonus,
        overflow_attack_buff,
        fang_anklet_bonus,
        mama_bear_beasts,
        bassgill_portrait,
        blingtron_sunglasses,
        reinforced_shield_charges,
        twin_lanterns_charges,
        tumbling_disaster_bonus,
        tumbling_disaster_avenge_stacks,
        first_death_share_stats,
        blood_golem_sticker,
        eternal_portrait_undead_buff,
        ritual_dagger,
        scrapsmith_portrait,
        snarky_portrait_bonus,
        sthara_sticker,
        boom_controller,
        evil_experiment,
        mechagon_adapter_charges,
        blood_amulet_count,
        thornspike_pauldron_count,
        unholy_sanctum_bonus,
        trusty_crowbar_buff,
        dragon_skull_buff,
        conductor_portrait,
        side_avenges,
        side_avenge_len,
        kibble_beast_attack,
        kibble_stacks,
        ceremonial_sword_attack,
        faerie_dragon_scale_charges,
        deathtouch_apple_charges,
        deathwhisper_sticker_bonus,
        bewitched_ribbon_bonus,
        dragons_battlecry_extra,
        kaboom_bot_bonus,
        impulsive_adjacent,
        bristlebach_portrait,
        macaw_portrait,
        fang_anklet_stacks,
        hero_power_extra_triggers,
        tavern_spell_extra_casts,
        czarina_gives_health,
        mindslasher_adjacent,
        comfy_coffin_undead_attack,
        miniature_ship_bonus,
        wizards_pipe_bonus,
        corrupted_baton_bonus,
        bluegill_flippers_bonus,
        flighty_portrait_bonus,
        lorewalker_scroll_bonus,
        lovely_locket,
        tide_raiser_portrait_charges,
        eye_of_dalaran,
        divine_signet_charges,
        funeral_wreath_charges,
        prevents_lethal,
        all_tribes_for_typeless,
        all_tribes_for_buddies,
        bronzebeard_portrait,
        secrets,
        secrets_len,
        has_lockbox,
        overflowed,
    } = effects;
    *season_15
        || *has_lockbox
        || *blessed_or_blighted
        || *anomalous_twin
        || *wingmen
        || fragrant_phylactery.is_some()
        || tentacular.is_some()
        || *extra_deathrattle_triggers > 0
        || *extra_battlecry_triggers > 0
        || *extra_rally_triggers > 0
        || *attack_per_kill > 0
        || *sprout
        || *deathly_phylactery_charges > 0
        || *slamma_sticker_count > 0
        || *boon_of_beetles > 0
        || *lionfish_portrait_count > 0
        || *jar_o_gems_count > 0
        || *diremuck_summons > 0
        || *soc_extra_triggers > 0
        || *first_soc_extra_triggers > 0
        || *start_effects_len > 0
        || start_effects.iter().any(Option::is_some)
        || start_effect_phases.iter().any(Option::is_some)
        || *combat_aura != crate::CombatAura::default()
        || *belcher_portrait_bonus != (0, 0)
        || *tiger_carving_bonus != (0, 0)
        || *overflow_attack_buff > 0
        || *fang_anklet_bonus != (0, 0)
        || *mama_bear_beasts > 0
        || *bassgill_portrait
        || *blingtron_sunglasses
        || *reinforced_shield_charges > 0
        || *twin_lanterns_charges > 0
        || *tumbling_disaster_bonus != (0, 0)
        || *tumbling_disaster_avenge_stacks > 0
        || *first_death_share_stats > 0
        || *blood_golem_sticker
        || *eternal_portrait_undead_buff != (0, 0)
        || *ritual_dagger
        || *scrapsmith_portrait
        || *snarky_portrait_bonus > 0
        || *sthara_sticker
        || *boom_controller
        || *evil_experiment
        || *mechagon_adapter_charges > 0
        || *blood_amulet_count > 0
        || *thornspike_pauldron_count > 0
        || *unholy_sanctum_bonus != (0, 0)
        || *trusty_crowbar_buff > 0
        || *dragon_skull_buff > 0
        || *conductor_portrait
        || *side_avenge_len > 0
        || side_avenges.iter().any(Option::is_some)
        || *kibble_beast_attack > 0
        || *kibble_stacks > 0
        || *ceremonial_sword_attack > 0
        || *faerie_dragon_scale_charges > 0
        || *deathtouch_apple_charges > 0
        || *deathwhisper_sticker_bonus != (0, 0)
        || *bewitched_ribbon_bonus != (0, 0)
        || *dragons_battlecry_extra > 0
        || *kaboom_bot_bonus > 0
        || *impulsive_adjacent
        || *bristlebach_portrait
        || *macaw_portrait
        || *fang_anklet_stacks > 0
        || *hero_power_extra_triggers > 0
        || *tavern_spell_extra_casts > 0
        || *czarina_gives_health
        || *mindslasher_adjacent
        || *comfy_coffin_undead_attack > 0
        || *miniature_ship_bonus != (0, 0)
        || *wizards_pipe_bonus != (0, 0)
        || *corrupted_baton_bonus != (0, 0)
        || *bluegill_flippers_bonus != (0, 0)
        || *flighty_portrait_bonus != (0, 0)
        || *lorewalker_scroll_bonus != (0, 0)
        || *lovely_locket
        || *tide_raiser_portrait_charges > 0
        || *eye_of_dalaran
        || *divine_signet_charges > 0
        || *funeral_wreath_charges > 0
        || *prevents_lethal
        || *all_tribes_for_typeless
        || *all_tribes_for_buddies
        || *bronzebeard_portrait
        || *secrets_len > 0
        || secrets.iter().any(Option::is_some)
        || *overflowed
}

fn has_non_duo_warband_features(warband: &Warband) -> bool {
    warband.deity.is_some()
        || !warband.hand.is_empty()
        || !warband.soul_fermenter_minions.is_empty()
        || !warband.pre_dead_aberrations.is_empty()
        || !warband.saved_units.is_empty()
        || !warband.space_queue.is_empty()
        || warband.beetle_bonus != (0, 0)
        || warband.tasty_lobster_level > 0
        || warband.deathrattles_triggered > 0
        || warband.automaton_count > 0
        || warband.spells_cast_this_game > 0
        || warband.tavern_spells_cast_this_game > 0
        || warband.discarded_this_game > 0
        || warband.whelps_summoned > 0
        || warband.sanlayn_scribe_deaths > 0
        || warband.elementals_played > 0
        || warband.tavern_spell_bonus != (0, 0)
        || warband.volumizer_bonus != (0, 0)
        || warband.eternal_knight_bonus != (0, 0)
        || warband.beast_aura != (0, 0)
        || warband.whelp_bonus != (0, 0)
        || combat_effects_active(&warband.effects)
}

fn to_duo_warband(
    mut warband: Warband,
    clear_soc: bool,
    side: CombatSide,
    unsupported: &mut Vec<UnsupportedEffect>,
) -> DuoWarband {
    if has_non_duo_warband_features(&warband) {
        unsupported.push(UnsupportedEffect {
            side: Some(side),
            source: EffectSource::Other,
            card_id: None,
            name: "Duos wave carryover".into(),
            carrier: None,
            detail: "DuoScenario does not yet carry over hero powers, trinkets, hand, deity, or scaling counters beyond Blood Gems and Undead Attack".into(),
            count: 1,
        });
    }
    if clear_soc {
        for minion in &mut warband.minions {
            minion.start_of_combat = None;
            minion.start_of_combat_rule = None;
        }
    }
    DuoWarband {
        tavern_tier: warband.tavern_tier,
        minions: warband.minions,
        blood_gem: warband.blood_gem,
        undead_attack_bonus: warband.undead_attack_bonus,
    }
}

fn decode_duos_wave_side(
    combat: &Combat,
    side: CombatSide,
    cards: &[Card],
    coverage_warnings: &mut Vec<CoverageWarning>,
    cards_absent: &mut usize,
    unmodeled_count: &mut usize,
) -> Result<Warband> {
    let (board, raw_fighter, snap_side) = match side {
        CombatSide::Friendly => (
            &combat.friendly,
            combat.setup.friendly,
            combat.snapshot.as_deref().map(|s| &s.friendly),
        ),
        CombatSide::Opposing => (
            &combat.opposing,
            combat.setup.opposing,
            combat.snapshot.as_deref().map(|s| &s.opposing),
        ),
    };
    let mut fighter = resolve_fighter(raw_fighter, combat.snapshot.is_some());
    if side == CombatSide::Opposing
        && is_ghost(combat)
        && fighter.effective_health.is_none_or(|hp| hp == 0)
    {
        fighter.effective_health = Some(GHOST_HEALTH);
    }
    let slot = snap_side.and_then(|s| logged_phylactery_slot(s, board));
    let carrier = slot.map(|(slot, _)| board[usize::from(slot.get() - 1)].entity_id);
    let mut units = board_minions_with_carrier(
        board,
        cards,
        fighter,
        carrier,
        snap_side.map(|s| s.minions.as_slice()),
    )?;
    if bg_state_engine::decisions::is_season_15_build(combat.setup.hs_build) {
        for unit in &mut units {
            unit.apply_season_15_card_rules();
        }
    }
    ensure!(
        units.iter().all(|unit| unit.tier.is_some()),
        "The log and card catalog are missing one or more minion tiers."
    );
    *cards_absent += units.iter().filter(|unit| !unit.card_known).count();
    let before = coverage_warnings.len();
    collect_coverage_warnings(side, &units, board, &combat.setup, true, coverage_warnings);
    *unmodeled_count += coverage_warnings[before..]
        .iter()
        .filter(|warning| !warning.unmodeled_effects.is_empty())
        .count();
    build_warband(
        fighter,
        units,
        combat.setup.hs_build,
        combat.snapshot.as_deref(),
        side,
        false,
        StartMode::FirstAttackSnapshot,
        Vec::new(),
        false,
        &mut Vec::new(),
    )
}

pub fn estimate_duos(
    waves: &[DuosCombat],
    teammate: Option<&Teammate>,
    cards: &[Card],
    settings: Settings,
) -> Result<Estimate> {
    let front = waves
        .first()
        .context("No Duos combat waves were recorded for this round.")?;
    let mut cards_absent_from_catalog = 0;
    let mut minions_with_unmodeled_effects = 0;
    let mut coverage_warnings = Vec::new();
    let mut unsupported_effects = Vec::new();

    let front_friendly_wb = decode_duos_wave_side(
        &front.combat,
        CombatSide::Friendly,
        cards,
        &mut coverage_warnings,
        &mut cards_absent_from_catalog,
        &mut minions_with_unmodeled_effects,
    )?;
    let front_opposing_wb = decode_duos_wave_side(
        &front.combat,
        CombatSide::Opposing,
        cards,
        &mut coverage_warnings,
        &mut cards_absent_from_catalog,
        &mut minions_with_unmodeled_effects,
    )?;
    unsupported_effects.extend(unsupported_effects_for_snapshot(
        front.combat.snapshot.as_deref(),
        &coverage_warnings,
        StartMode::FirstAttackSnapshot,
    ));

    let friendly_reserve = waves[1..]
        .iter()
        .find(|wave| wave.friendly_seat != front.friendly_seat);
    let friendly_reserve_wb = if let Some(wave) = friendly_reserve {
        let before = coverage_warnings.len();
        let mut wb = decode_duos_wave_side(
            &wave.combat,
            CombatSide::Friendly,
            cards,
            &mut coverage_warnings,
            &mut cards_absent_from_catalog,
            &mut minions_with_unmodeled_effects,
        )?;
        let extra = unsupported_effects_for_snapshot(
            wave.combat.snapshot.as_deref(),
            &coverage_warnings[before..],
            StartMode::FirstAttackSnapshot,
        );
        unsupported_effects.extend(
            extra
                .into_iter()
                .filter(|effect| effect.side == Some(CombatSide::Friendly)),
        );
        if let Some(snap) = wave.combat.snapshot.as_deref() {
            let (hand, _) = hand_minions(
                &snap.friendly,
                cards,
                resolve_fighter(wave.combat.setup.friendly, true),
                wb.effects.season_15,
            );
            wb.hand = hand;
        }
        to_duo_warband(wb, true, CombatSide::Friendly, &mut unsupported_effects)
    } else if let Some(tm) = teammate.filter(|tm| {
        tm.seat != front.friendly_seat && (!tm.friendly.is_empty() || tm.snapshot.is_some())
    }) {
        let mut fighter = resolve_fighter(tm.fighter.unwrap_or_default(), tm.snapshot.is_some());
        fighter.tavern_tier = fighter.tavern_tier.or(tm.tavern_tier);
        let snap_minions = tm.snapshot.as_ref().map(|s| s.minions.as_slice());
        let units = board_minions_with_mode(
            &tm.friendly,
            cards,
            fighter,
            None,
            snap_minions,
            StartMode::PreCombat,
        )?;
        ensure!(
            units.iter().all(|unit| unit.tier.is_some()),
            "The log and card catalog are missing one or more teammate minion tiers."
        );
        cards_absent_from_catalog += units.iter().filter(|unit| !unit.card_known).count();
        let before = coverage_warnings.len();
        for unit in &units {
            if !unit.card_known || !unit.unmodeled_effects.is_empty() {
                coverage_warnings.push(CoverageWarning {
                    side: CombatSide::Friendly,
                    minion: unit.name.into(),
                    card_id: None,
                    catalog_entry_missing: !unit.card_known,
                    unmodeled_effects: unit.unmodeled_effects.clone(),
                });
            }
        }
        minions_with_unmodeled_effects += coverage_warnings[before..]
            .iter()
            .filter(|warning| !warning.unmodeled_effects.is_empty())
            .count();
        let tier = fighter
            .tavern_tier
            .filter(|tier| (1..=7).contains(tier))
            .unwrap_or(1);
        if tm.snapshot.is_none() {
            unsupported_effects.push(UnsupportedEffect {
                side: Some(CombatSide::Friendly),
                source: EffectSource::MissingSnapshot,
                card_id: None,
                name: "Teammate snapshot".into(),
                carrier: None,
                detail: "Teammate reserve effects were not recorded in a full snapshot".into(),
                count: 1,
            });
        }
        DuoWarband {
            tavern_tier: tier,
            minions: units.into_iter().map(|unit| unit.stats).collect(),
            blood_gem: fighter.blood_gem.unwrap_or_default(),
            undead_attack_bonus: fighter.undead_attack_bonus.unwrap_or_default(),
        }
    } else {
        unsupported_effects.push(UnsupportedEffect {
            side: Some(CombatSide::Friendly),
            source: EffectSource::MissingSnapshot,
            card_id: None,
            name: "Reserve warband".into(),
            carrier: None,
            detail: "Friendly reserve warband was not revealed in this Duos round".into(),
            count: 1,
        });
        DuoWarband {
            tavern_tier: 1,
            minions: Vec::new(),
            blood_gem: Default::default(),
            undead_attack_bonus: 0,
        }
    };

    let opposing_reserve = waves[1..]
        .iter()
        .find(|wave| wave.opposing_seat != front.opposing_seat);
    let opposing_reserve_wb = if let Some(wave) = opposing_reserve {
        let before = coverage_warnings.len();
        let mut wb = decode_duos_wave_side(
            &wave.combat,
            CombatSide::Opposing,
            cards,
            &mut coverage_warnings,
            &mut cards_absent_from_catalog,
            &mut minions_with_unmodeled_effects,
        )?;
        let extra = unsupported_effects_for_snapshot(
            wave.combat.snapshot.as_deref(),
            &coverage_warnings[before..],
            StartMode::FirstAttackSnapshot,
        );
        unsupported_effects.extend(
            extra
                .into_iter()
                .filter(|effect| effect.side == Some(CombatSide::Opposing)),
        );
        if let Some(snap) = wave.combat.snapshot.as_deref() {
            let (hand, _) = hand_minions(
                &snap.opposing,
                cards,
                resolve_fighter(wave.combat.setup.opposing, true),
                wb.effects.season_15,
            );
            wb.hand = hand;
        }
        to_duo_warband(wb, true, CombatSide::Opposing, &mut unsupported_effects)
    } else {
        unsupported_effects.push(UnsupportedEffect {
            side: Some(CombatSide::Opposing),
            source: EffectSource::MissingSnapshot,
            card_id: None,
            name: "Reserve warband".into(),
            carrier: None,
            detail: "Opponent reserve warband was not revealed in combat waves".into(),
            count: 1,
        });
        DuoWarband {
            tavern_tier: 1,
            minions: Vec::new(),
            blood_gem: Default::default(),
            undead_attack_bonus: 0,
        }
    };

    let friendly_health = front
        .combat
        .setup
        .friendly
        .effective_health
        .or_else(|| teammate.and_then(|tm| tm.effective_health))
        .filter(|&hp| hp > 0)
        .context("Friendly team Health and Armor totals are missing from the log.")?;
    let opponent_health = if is_ghost(&front.combat)
        && front
            .combat
            .setup
            .opposing
            .effective_health
            .is_none_or(|hp| hp == 0)
    {
        GHOST_HEALTH
    } else {
        front
            .combat
            .setup
            .opposing
            .effective_health
            .filter(|&hp| hp > 0)
            .context("Opposing team Health and Armor totals are missing from the log.")?
    };
    let damage_cap = match front
        .combat
        .setup
        .damage_cap
        .context("The damage cap is missing from the log.")?
    {
        DamageCap::Uncapped => None,
        DamageCap::Capped(cap) => Some(cap),
    };
    let damage_cap = front
        .combat
        .snapshot
        .as_deref()
        .and_then(quest_rewards::damage_cap_override)
        .or(damage_cap);

    let scenario = DuoScenario {
        friendly: DuoTeam {
            effective_health: friendly_health,
            warbands: [
                to_duo_warband(
                    front_friendly_wb,
                    true,
                    CombatSide::Friendly,
                    &mut unsupported_effects,
                ),
                friendly_reserve_wb,
            ],
        },
        opponent: DuoTeam {
            effective_health: opponent_health,
            warbands: [
                to_duo_warband(
                    front_opposing_wb,
                    true,
                    CombatSide::Opposing,
                    &mut unsupported_effects,
                ),
                opposing_reserve_wb,
            ],
        },
        damage_cap,
    };
    let simulation = crate::simulate_duos(&scenario, settings)?;
    Ok(Estimate {
        simulation,
        cards_absent_from_catalog,
        minions_with_unmodeled_effects,
        coverage_warnings,
        unsupported_effects,
    })
}
