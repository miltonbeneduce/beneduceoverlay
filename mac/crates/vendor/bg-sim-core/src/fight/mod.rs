use super::{
    AvengeEffect, BattlecryEffect, BloodGem, BrukanElement, CombatSecret, CombatStatDoubler,
    Deathrattle, DeityKind, DuoScenario, EternalKnight, FragrantPhylactery, FriendlyDeathrattle,
    GrantedDeathrattleKind, InHandStartOfCombat, Keyword, MAX_BOARD_SIZE, MAX_SIDE_START_EFFECTS,
    Minion, OnAllyStatGainEffect, OnBattlecryEffect, OnBloodGemEffect, OnFriendlyAttackEffect,
    OnFriendlyDeathEffect, OnFriendlyKillEffect, OnFriendlyTauntAttackedEffect, OnHandAddEffect,
    OnLoseShieldEffect, OnRebornEffect, OnSelfKillEffect, OnSummonEffect, OnTakeDamageEffect,
    OnTavernSpellEffect, RallyEffect, ReplayStep, ReplayUnit, Scenario, SideAvengeEffect,
    SideStartEffect, SpaceSummon, StartMode, StartOfCombat, StartOfCombatRule, StartPhase,
    TrialRandom, Tribe,
};
use anyhow::{Result, ensure};
use std::num::NonZeroUsize;

mod pools;
mod state;
#[cfg(test)]
mod tests;

use pools::{
    build_deathrattle_pool, build_shop_pool, build_undead_creation_pool, build_undead_pool,
};
use state::*;
pub(super) use state::{Board, FightState, Unit};

const MAX_ATTACKS: u32 = 2_048;
const MAX_HAND_SIZE: usize = 10;

#[derive(Clone, Copy)]
enum CombatSpell {
    GoldrinnBlessing,
    ShinyRing,
    ChefsChoice { target: usize },
    MightyDragonbreath,
    ShiftingTide { target: usize },
}

fn add_attack(attack: i32, bonus: u32) -> i32 {
    attack.saturating_add(i32::try_from(bonus).unwrap_or(i32::MAX))
}

#[derive(Clone, Copy)]
pub(super) struct Spawn {
    summoned_knight: Option<EternalKnight>,
    friendly_effect: Option<FriendlyDeathrattle>,
    destroy_killer: bool,
    tribes: u16,
    count: u8,
    attack: i32,
    health: i32,
    tier: u8,
    flags: u16,
    friendly_attack_buff: i32,
    summoned_deathrattle: Option<NonZeroUsize>,
    attack_immediately: bool,
}

impl Spawn {
    fn register(effect: &Deathrattle, spawns: &mut Vec<Self>) -> Result<NonZeroUsize> {
        ensure!(
            effect.attack >= 0
                && effect.health > 0
                && effect.tier <= 7
                && effect.count <= 7
                && (effect.count > 0 || effect.friendly_effect.is_some() || effect.destroy_killer)
                && effect.friendly_attack_buff >= 0,
            "Invalid Deathrattle summon"
        );
        let summoned_deathrattle = effect
            .summoned_deathrattle
            .as_deref()
            .map(|child| Self::register(child, spawns))
            .transpose()?;
        spawns.push(Self {
            summoned_knight: effect.summoned_knight,
            destroy_killer: effect.destroy_killer,
            friendly_effect: effect.friendly_effect,
            tribes: effect
                .tribes
                .iter()
                .fold(0, |mask, tribe| mask | tribe.bit()),
            count: effect.count,
            attack: effect.attack,
            health: effect.health,
            tier: effect.tier,
            flags: effect
                .keywords
                .iter()
                .fold(0, |flags, keyword| flags | keyword.bit()),
            friendly_attack_buff: effect.friendly_attack_buff,
            summoned_deathrattle,
            attack_immediately: effect.attack_immediately,
        });
        Ok(NonZeroUsize::new(spawns.len()).unwrap())
    }
}

#[derive(Clone, Copy, Default)]
struct DeathWave {
    units: [(usize, Unit); MAX_BOARD_SIZE],
    len: usize,
    tokens_through: [usize; MAX_BOARD_SIZE],
    knight_deaths_before: u32,
    sanlayn_deaths_before: u32,
    undead_bonus_before: u32,
    deity_ready_before_wave: bool,
}

impl Board {
    #[allow(clippy::too_many_arguments)]
    fn from_warband_with_golden(
        tier: u8,
        minions: &[Minion],
        blood_gem: BloodGem,
        undead_attack_bonus: u32,
        beetle_bonus: (u32, u32),
        spawns: &mut Vec<Spawn>,
        templates: &mut Vec<UnitTemplate>,
        golden_units: &mut Vec<Unit>,
    ) -> Result<Self> {
        ensure!(
            (1..=7).contains(&tier) && minions.len() <= MAX_BOARD_SIZE,
            "Invalid warband tier or size"
        );
        let mut board = Self {
            tier,
            blood_gem,
            undead_attack_bonus,
            beetle_attack_bonus: beetle_bonus.0,
            beetle_health_bonus: beetle_bonus.1,
            ..Default::default()
        };
        for minion in minions {
            let mut unit = Unit::from_minion_compiled(
                minion,
                spawns,
                templates,
                golden_units,
                &mut board.dr_overflow,
                &mut board.dr_overflow_len,
            )?;
            if minion.reborn_attack.is_some() && unit.is_tribe(Tribe::Undead) {
                unit.reborn_attack = add_attack(unit.reborn_attack, undead_attack_bonus);
            }
            board.insert_raw(board.len(), unit, templates);
        }
        Ok(board)
    }

    fn save_unit(&mut self, mut unit: Unit) -> Option<u8> {
        let idx = usize::from(self.saved_len);
        if idx >= self.saved_slots.len() {
            return None;
        }
        unit.serial = 0;
        unit.killed_by = 0;
        unit.set_bit(ubits::KILLED_BY_ATTACK, false);
        unit.set_bit(ubits::LETHAL_HIT, false);
        unit.set_bit(ubits::SHIELD_LOST, false);
        unit.set_bit(ubits::VENOMOUS_LOST, false);
        unit.took_damage_events = 0;
        unit.pending_attacks = 0;
        unit.reaction_order = 0;
        unit.set_bit(ubits::SOC_CONSUMED, true);
        let pool_idx = self.alloc_side_unit(unit)?;
        self.saved_slots[idx] = pool_idx;
        self.saved_len += 1;
        Some(idx as u8)
    }

    fn soc_repeat_count(&mut self, static_effects: &StaticEffects) -> usize {
        let mut repeats = 1_usize + usize::from(static_effects.soc_extra_triggers);
        if !self.bbit(bbits::FIRST_SOC_CONSUMED) {
            self.set_bbit(bbits::FIRST_SOC_CONSUMED, true);
            repeats += usize::from(static_effects.first_soc_extra_triggers);
        }
        repeats
    }

    fn push_space_summon(&mut self, summon: SpaceSummon) {
        let idx = usize::from(self.space_queue_len);
        if idx < self.space_queue.len() {
            self.space_queue[idx] = Some(summon);
            self.space_queue_len += 1;
        }
    }

    fn insert_raw(
        &mut self,
        position: usize,
        mut unit: Unit,
        templates: &[UnitTemplate],
    ) -> Option<usize> {
        let len = self.len();
        if len == MAX_BOARD_SIZE {
            return None;
        }
        let tpl = &templates[usize::from(unit.template)];
        if !unit.bit(ubits::SOC_CONSUMED)
            && (tpl.start_of_combat.is_some()
                || tpl.start_of_combat_rule.is_some()
                || tpl.extra_start_of_combat_rule.is_some())
        {
            self.set_bbit(bbits::HAS_SOC, true);
        }
        self.active_hooks |= tpl.hooks;
        self.serial = self.serial.saturating_add(1).max(1);
        unit.serial = self.serial;
        unit.set_bit(ubits::RECEIVED_ECLIPSION, false);
        self.slots.copy_within(position..len, position + 1);
        self.slots[position] = unit;
        self.len += 1;
        if position < self.next_attacker_idx() {
            self.next_attacker += 1;
        }
        Some(position)
    }

    fn apply_tribe_auras(
        &self,
        unit: &mut Unit,
        static_effects: &StaticEffects,
        templates: &[UnitTemplate],
    ) {
        let tpl = unit.tpl(templates);
        if static_effects.all_tribes_for_typeless && unit.tribes == 0 {
            unit.tribes = Tribe::All.bit();
        }
        if static_effects.all_tribes_for_buddies && tpl.is_buddy {
            unit.tribes |= Tribe::All.bit();
        }
        if static_effects.bronzebeard_portrait && tpl.is_brann {
            unit.tribes |= Tribe::Murloc.bit() | Tribe::Dragon.bit();
        }
    }

    fn should_double_combat_stats(&self, target: usize, templates: &[UnitTemplate]) -> bool {
        if self.active_hooks & hooks::STAT_DOUBLER == 0 {
            return false;
        }
        let unit = &self.slots[target];
        if unit.tpl(templates).combat_stat_doubler == Some(CombatStatDoubler::SelfOnly) {
            return true;
        }
        if !unit.is_tribe(Tribe::Dragon) {
            return false;
        }
        if target > 0
            && !self.slots[target - 1].is_dead()
            && self.slots[target - 1].tpl(templates).combat_stat_doubler
                == Some(CombatStatDoubler::AdjacentDragons)
        {
            return true;
        }
        if target + 1 < self.len()
            && !self.slots[target + 1].is_dead()
            && self.slots[target + 1].tpl(templates).combat_stat_doubler
                == Some(CombatStatDoubler::AdjacentDragons)
        {
            return true;
        }
        self.slots[..self.len()].iter().any(|u| {
            !u.is_dead()
                && u.tpl(templates).combat_stat_doubler == Some(CombatStatDoubler::AllDragons)
        })
    }

    fn add_stats_with_doubler(
        &mut self,
        target: usize,
        attack: i32,
        health: i32,
        templates: &[UnitTemplate],
    ) -> (i32, i32, bool) {
        let (attack, health) = if self.should_double_combat_stats(target, templates) {
            (
                if attack > 0 {
                    attack.saturating_mul(2)
                } else {
                    attack
                },
                if health > 0 {
                    health.saturating_mul(2)
                } else {
                    health
                },
            )
        } else {
            (attack, health)
        };
        let threshold_shield = self.slots[target].add_stats(attack, health);
        (attack, health, threshold_shield)
    }

    fn grant_stats(&mut self, target: usize, attack: i32, health: i32, templates: &[UnitTemplate]) {
        if target >= self.len() || (attack == 0 && health == 0) {
            return;
        }
        let (attack, health, threshold_shield) =
            self.add_stats_with_doubler(target, attack, health, templates);
        if (attack > 0 || health > 0) && (self.active_hooks & hooks::ALLY_STAT_GAIN) != 0 {
            self.notify_stat_gain(target, attack, health, true, templates);
        }
        if threshold_shield && (self.active_hooks & hooks::BONUS_KEYWORD_GAINED) != 0 {
            self.notify_bonus_keyword_gained(templates, None, 0);
        }
    }

    fn notify_stat_gain(
        &mut self,
        target: usize,
        attack: i32,
        health: i32,
        allow_secondary: bool,
        templates: &[UnitTemplate],
    ) {
        let len = self.len();
        if target >= len || (!allow_secondary && health <= 0 && attack <= 0) {
            return;
        }
        if let Some(OnAllyStatGainEffect::SelfStatsToDeity { multiplier }) =
            self.slots[target].tpl(templates).on_ally_stat_gain
        {
            let mult = i32::from(multiplier.get());
            self.buff_deity_stat_delta(
                attack.max(0).saturating_mul(mult),
                health.max(0).saturating_mul(mult),
                templates,
            );
        }
        if attack > 0
            && let Some(OnAllyStatGainEffect::ImproveSelfDrHealth { health: step }) =
                self.slots[target].tpl(templates).on_ally_stat_gain
        {
            let tpl = self.slots[target].tpl(templates);
            let mult = if self.slots[target].bit(ubits::GOLDEN) && !tpl.was_golden {
                2
            } else {
                1
            };
            self.slots[target].mut_a = self.slots[target]
                .mut_a
                .saturating_add(i32::from(step).saturating_mul(mult));
        }
        let target_is_all = self.slots[target].tribes & Tribe::All.bit() != 0;
        let mut attacker_health_bonus = 0_i32;
        let mut gains = [(0_usize, 0_i32, 0_i32); MAX_BOARD_SIZE];
        let mut gain_len = 0;
        for (idx, unit) in self.slots[..len].iter().enumerate() {
            if unit.is_dead() {
                continue;
            }
            match unit.tpl(templates).on_ally_stat_gain {
                Some(OnAllyStatGainEffect::BuffAttackerHealthOnAttackGain { health: bonus })
                    if attack > 0 && allow_secondary =>
                {
                    attacker_health_bonus = attacker_health_bonus.saturating_add(i32::from(bonus));
                }
                Some(OnAllyStatGainEffect::BuffSelfOnOtherStatGain {
                    attack: a,
                    health: h,
                }) if allow_secondary && idx != target => {
                    gains[gain_len] = (idx, i32::from(a), i32::from(h));
                    gain_len += 1;
                }
                Some(OnAllyStatGainEffect::MirrorAmalgamStatGain { multiplier })
                    if allow_secondary && idx != target && target_is_all =>
                {
                    let mult = i32::from(multiplier.get());
                    let a = attack.max(0).saturating_mul(mult);
                    let h = health.max(0).saturating_mul(mult);
                    if a > 0 || h > 0 {
                        gains[gain_len] = (idx, a, h);
                        gain_len += 1;
                    }
                }
                Some(OnAllyStatGainEffect::MirrorOtherHealthGain { multiplier })
                    if idx != target && health > 0 =>
                {
                    let mult = i32::from(multiplier.get());
                    let h = health.saturating_mul(mult);
                    if h > 0 {
                        gains[gain_len] = (idx, 0, h);
                        gain_len += 1;
                    }
                }
                _ => {}
            }
        }
        if attacker_health_bonus > 0 {
            let (_, gained_hp, _) =
                self.add_stats_with_doubler(target, 0, attacker_health_bonus, templates);
            if allow_secondary && gained_hp > 0 {
                self.notify_stat_gain(target, 0, gained_hp, false, templates);
            }
        }
        for &(idx, a, h) in &gains[..gain_len] {
            let (_, gained_hp, gained_shield) = self.add_stats_with_doubler(idx, a, h, templates);
            if gained_shield {
                self.notify_bonus_keyword_gained(templates, None, 0);
            }
            if allow_secondary && gained_hp > 0 {
                self.notify_stat_gain(idx, 0, gained_hp, false, templates);
            }
        }
    }

    fn grant_hand_stats(
        &mut self,
        hand_idx: usize,
        attack: i32,
        health: i32,
        templates: &[UnitTemplate],
    ) {
        if hand_idx >= usize::from(self.hand_len) || (attack == 0 && health == 0) {
            return;
        }
        self.hand[hand_idx].add_stats(attack, health);
        if health > 0 && (self.active_hooks & hooks::ALLY_STAT_GAIN) != 0 {
            for idx in 0..self.len() {
                if !self.slots[idx].is_dead()
                    && let Some(OnAllyStatGainEffect::MirrorOtherHealthGain { multiplier }) =
                        self.slots[idx].tpl(templates).on_ally_stat_gain
                {
                    let h = health.saturating_mul(i32::from(multiplier.get()));
                    self.add_stats_with_doubler(idx, 0, h, templates);
                }
            }
        }
    }

    fn buff_deity_stats(&mut self, attack: u16, health: u16, templates: &[UnitTemplate]) {
        self.buff_deity_stat_delta(i32::from(attack), i32::from(health), templates);
    }

    fn buff_deity_stat_delta(&mut self, attack: i32, health: i32, templates: &[UnitTemplate]) {
        if attack == 0 && health == 0 {
            return;
        }
        if self.deity_packed != 0 {
            self.deity_attack = self.deity_attack.saturating_add(attack);
            self.deity_health = self.deity_health.saturating_add(health);
        }
        for idx in 0..self.len() {
            if !self.slots[idx].is_dead() && self.slots[idx].deity().is_some() {
                self.grant_stats(idx, attack, health, templates);
            }
        }
    }

    fn make_golden(&mut self, index: usize, pools: CombatPools<'_>) {
        if index >= self.len()
            || self.slots[index].is_dead()
            || self.slots[index].bit(ubits::GOLDEN)
        {
            return;
        }
        let unit = self.slots[index];
        let tpl = *unit.tpl(pools.templates);
        if let Some(slot) = tpl.golden_slot {
            let mut golden = pools.golden_units[usize::from(slot.get()) - 1];
            let bonus_atk = unit.attack.saturating_sub(tpl.base_attack).max(0);
            let max_hp = unit.health.saturating_add(unit.damage);
            let bonus_hp = max_hp.saturating_sub(tpl.base_health).max(0);
            golden.serial = unit.serial;
            golden.damage = unit.damage;
            golden.attack = golden.attack.saturating_add(bonus_atk);
            golden.health = golden
                .health
                .saturating_add(bonus_hp)
                .saturating_sub(unit.damage);
            golden.add_flag_bits(unit.flags());
            golden.add_initial_flag_bits(unit.initial_flags());
            if unit.shield_hits() > golden.shield_hits() {
                golden.set_shield_hits(unit.shield_hits());
            }
            golden.set_bit(
                ubits::FRAGRANT_PHYLACTERY,
                unit.bit(ubits::FRAGRANT_PHYLACTERY),
            );
            golden.blood_gem_atk = unit.blood_gem_atk;
            golden.blood_gem_hp = unit.blood_gem_hp;
            golden.salvage_slots = unit.salvage_slots;
            golden.set_salvage_len(unit.salvage_len());
            golden.granted_drs = unit.granted_drs;
            golden.set_granted_dr_len(unit.granted_dr_len());
            golden.dr_overflow_slot =
                (golden.dr_overflow_slot & 0x0F) | (unit.dr_overflow_slot & 0xF0);
            golden.leapfrogger_normal = unit.leapfrogger_normal;
            golden.leapfrogger_golden = unit.leapfrogger_golden;
            golden.set_bit(
                ubits::RECEIVED_ECLIPSION,
                unit.bit(ubits::RECEIVED_ECLIPSION),
            );
            self.slots[index] = golden;
            self.recompute_hooks(pools.templates);
            self.slots[index].check_attack_threshold();
        } else {
            let unit = &mut self.slots[index];
            unit.set_bit(ubits::GOLDEN, true);
            let add_atk = if tpl.base_attack > 0 {
                tpl.base_attack
            } else {
                unit.attack.max(0)
            };
            let add_hp = if tpl.base_health > 0 {
                tpl.base_health
            } else {
                unit.health.max(0)
            };
            unit.reborn_attack = unit.reborn_attack.saturating_add(add_atk);
            unit.add_stats(add_atk, add_hp);
        }
    }

    fn distinct_tribe_count(&self) -> usize {
        let len = self.len();
        let (specific_mask, all_count) = (
            self.slots[..len]
                .iter()
                .filter(|u| !u.is_dead())
                .fold(0_u16, |mask, u| mask | (u.tribes & !Tribe::All.bit())),
            self.slots[..len]
                .iter()
                .filter(|u| !u.is_dead() && u.tribes & Tribe::All.bit() != 0)
                .count(),
        );
        (specific_mask.count_ones() as usize + all_count).min(11)
    }

    fn distinct_tribe_targets(
        &self,
        exclude: Option<usize>,
        random: &mut TrialRandom,
    ) -> ([usize; MAX_BOARD_SIZE], usize) {
        let len = self.len();
        let mut picked = [false; MAX_BOARD_SIZE];
        let mut out = [0_usize; MAX_BOARD_SIZE];
        let mut out_len = 0_usize;
        for &(tribe, _) in &Tribe::ALL {
            if tribe == Tribe::All {
                continue;
            }
            let mut candidates = [0_usize; MAX_BOARD_SIZE];
            let mut count = 0_usize;
            for (idx, u) in self.slots[..len].iter().enumerate() {
                if !picked[idx]
                    && Some(idx) != exclude
                    && !u.is_dead()
                    && (u.tribes & tribe.bit() != 0)
                {
                    candidates[count] = idx;
                    count += 1;
                }
            }
            if count == 0 {
                for (idx, u) in self.slots[..len].iter().enumerate() {
                    if !picked[idx] && Some(idx) != exclude && !u.is_dead() && u.is_tribe(tribe) {
                        candidates[count] = idx;
                        count += 1;
                    }
                }
            }
            if count > 0 {
                let chosen = candidates[usize::from(random.choose(count as u8))];
                picked[chosen] = true;
                out[out_len] = chosen;
                out_len += 1;
            }
        }
        (out, out_len)
    }

    fn buff_random_per_distinct_tribe(
        &mut self,
        attack: i32,
        health: i32,
        exclude: Option<usize>,
        templates: &[UnitTemplate],
        random: &mut TrialRandom,
    ) {
        let (targets, len) = self.distinct_tribe_targets(exclude, random);
        for &idx in &targets[..len] {
            self.grant_stats(idx, attack, health, templates);
        }
    }

    fn buff_whelps_this_game(&mut self, attack: i32, health: i32, templates: &[UnitTemplate]) {
        self.whelp_bonus.0 = self.whelp_bonus.0.saturating_add(attack);
        self.whelp_bonus.1 = self.whelp_bonus.1.saturating_add(health);
        if (self.active_hooks & hooks::WHELP) != 0 {
            for pos in 0..self.len() {
                if !self.slots[pos].is_dead() && self.slots[pos].tpl(templates).is_whelp {
                    self.grant_stats(pos, attack, health, templates);
                }
            }
        }
        for pos in 0..usize::from(self.hand_len) {
            if self.hand[pos].tpl(templates).is_whelp {
                self.grant_hand_stats(pos, attack, health, templates);
            }
        }
    }

    fn live_tavern_spell_bonus(&self, templates: &[UnitTemplate]) -> (i32, i32) {
        let mut atk = i32::from(self.tavern_spell_bonus.0);
        let mut hp = i32::from(self.tavern_spell_bonus.1);
        if (self.active_hooks & hooks::SPELL_AURA_OR_EXTRA) != 0 {
            for unit in &self.slots[..self.len()] {
                if !unit.is_dead() {
                    let aura = unit.tpl(templates).tavern_spell_aura;
                    atk = atk.saturating_add(i32::from(aura.0));
                    hp = hp.saturating_add(i32::from(aura.1));
                }
            }
        }
        (atk, hp)
    }

    fn improve_undead_attack(&mut self, attack: u32) {
        if attack == 0 {
            return;
        }
        self.undead_attack_bonus = self.undead_attack_bonus.saturating_add(attack);
        self.undead_attack_gained_in_combat =
            self.undead_attack_gained_in_combat.saturating_add(attack);
        let len = self.len();
        for unit in &mut self.slots[..len] {
            unit.gain_undead_attack(attack);
        }
        for unit in &mut self.hand[..usize::from(self.hand_len)] {
            unit.gain_undead_attack(attack);
        }
    }

    fn improve_beasts_wherever(&mut self, attack: i32, health: i32, templates: &[UnitTemplate]) {
        self.beast_aura_attack = self.beast_aura_attack.saturating_add(attack);
        self.beast_aura_health = self.beast_aura_health.saturating_add(health);
        self.beast_aura_in_hand.0 = self.beast_aura_in_hand.0.saturating_add(attack);
        self.beast_aura_in_hand.1 = self.beast_aura_in_hand.1.saturating_add(health);
        for index in 0..self.len() {
            if !self.slots[index].is_dead() && self.slots[index].is_tribe(Tribe::Beast) {
                self.grant_stats(index, attack, health, templates);
            }
        }
        for index in 0..usize::from(self.hand_len) {
            if self.hand[index].is_tribe(Tribe::Beast) {
                self.grant_hand_stats(index, attack, health, templates);
            }
        }
    }

    fn improve_tavern_spells(&mut self, attack: u16, health: u16) {
        self.tavern_spell_bonus.0 = self.tavern_spell_bonus.0.saturating_add(attack);
        self.tavern_spell_bonus.1 = self.tavern_spell_bonus.1.saturating_add(health);
    }

    fn trigger_hand_add_listeners(&mut self, templates: &[UnitTemplate]) {
        if self.active_hooks & hooks::CARD_ADDED == 0 {
            return;
        }
        let mut deity_atk = 0_u16;
        let mut deity_hp = 0_u16;
        let mut tribe_buffs = [(Tribe::Beast, 0_i32, 0_i32); MAX_BOARD_SIZE];
        let mut tribe_buffs_len = 0_usize;
        let mut random_other_buffs = [(0_u16, Tribe::Beast, 0_i32, 0_i32, 0_u8); MAX_BOARD_SIZE];
        let mut random_other_len = 0_usize;
        for board_unit in &self.slots[..self.len()] {
            if board_unit.is_dead() {
                continue;
            }
            match board_unit.tpl(templates).on_card_added_to_hand {
                Some(OnHandAddEffect::BuffDeity { attack, health }) => {
                    deity_atk = deity_atk.saturating_add(attack);
                    deity_hp = deity_hp.saturating_add(health);
                }
                Some(OnHandAddEffect::BuffTribe {
                    tribe,
                    attack,
                    health,
                }) => {
                    tribe_buffs[tribe_buffs_len] = (tribe, i32::from(attack), i32::from(health));
                    tribe_buffs_len += 1;
                }
                Some(OnHandAddEffect::BuffRandomOtherTribe {
                    tribe,
                    attack,
                    health,
                    repeats,
                }) => {
                    random_other_buffs[random_other_len] = (
                        board_unit.serial,
                        tribe,
                        i32::from(attack),
                        i32::from(health),
                        repeats.get(),
                    );
                    random_other_len += 1;
                }
                None => {}
            }
        }
        self.buff_deity_stats(deity_atk, deity_hp, templates);
        for &(tribe, atk, hp) in &tribe_buffs[..tribe_buffs_len] {
            for pos in 0..self.len() {
                if !self.slots[pos].is_dead() && self.slots[pos].is_tribe(tribe) {
                    self.grant_stats(pos, atk, hp, templates);
                }
            }
        }
        for &(source_serial, tribe, atk, hp, repeats) in &random_other_buffs[..random_other_len] {
            for rep in 0..repeats {
                let mut candidates = [0_usize; MAX_BOARD_SIZE];
                let mut count = 0_usize;
                for (pos, unit) in self.slots[..self.len()].iter().enumerate() {
                    if !unit.is_dead() && unit.serial != source_serial && unit.is_tribe(tribe) {
                        candidates[count] = pos;
                        count += 1;
                    }
                }
                if count > 0 {
                    let seed = usize::from(self.serial)
                        .wrapping_add(usize::from(source_serial))
                        .wrapping_add(usize::from(rep));
                    let target = candidates[seed % count];
                    self.grant_stats(target, atk, hp, templates);
                }
            }
        }
    }

    fn trigger_non_minion_hand_add(&mut self, templates: &[UnitTemplate]) {
        if usize::from(self.hand_len) >= MAX_HAND_SIZE {
            return;
        }
        self.trigger_hand_add_listeners(templates);
    }

    fn trigger_lockbox_gain(&mut self, templates: &[UnitTemplate]) {
        if !self.bbit(bbits::HAS_LOCKBOX) {
            self.set_bbit(bbits::HAS_LOCKBOX, true);
            self.trigger_non_minion_hand_add(templates);
        }
    }

    fn buff_random_hand(
        &mut self,
        attack: i32,
        health: i32,
        templates: &[UnitTemplate],
        random: &mut TrialRandom,
    ) {
        let len = usize::from(self.hand_len);
        if len > 0 && (attack != 0 || health != 0) {
            let chosen = usize::from(random.choose(len as u8));
            self.grant_hand_stats(chosen, attack, health, templates);
        }
    }

    fn gain_random_volumizer(
        &mut self,
        count: u8,
        pools: CombatPools<'_>,
        random: &mut TrialRandom,
    ) {
        for _ in 0..count {
            let (base_a, base_h) = match random.choose(3) {
                0 => (3_i32, 1_i32),
                1 => (1_i32, 3_i32),
                _ => (3_i32, 3_i32),
            };
            let atk = base_a.saturating_add(self.volumizer_bonus.0);
            let hp = base_h.saturating_add(self.volumizer_bonus.1);
            let unit = Unit {
                attack: atk,
                reborn_attack: atk,
                health: hp,
                tier_and_dr_len: 2,
                tribes: Tribe::Mech.bit(),
                template: TPL_VOLUMIZER,
                ..Unit::default()
            };
            self.add_to_hand(unit, pools);
        }
    }

    fn gain_random_chromadrake(
        &mut self,
        count: u8,
        pools: CombatPools<'_>,
        random: &mut TrialRandom,
    ) {
        const CHROMADRAKES: [(i32, i32); 5] = [(4, 4), (4, 6), (3, 5), (5, 3), (6, 4)];
        for _ in 0..count {
            let (atk, hp) = CHROMADRAKES[usize::from(random.choose(5))];
            let unit = Unit {
                attack: atk,
                reborn_attack: atk,
                health: hp,
                tier_and_dr_len: 3,
                tribes: Tribe::Dragon.bit(),
                template: TPL_CHROMADRAKE,
                ..Unit::default()
            };
            self.add_to_hand(unit, pools);
        }
    }

    fn gain_random_tier6(&mut self, count: u8, pools: CombatPools<'_>, random: &mut TrialRandom) {
        for _ in 0..count {
            if let Some(unit) = pick_pool_unit(pools.shop, |u| u.tier() == 6, random) {
                let unit = self.prepare_pool_unit(unit, pools.templates);
                self.add_to_hand(unit, pools);
            }
        }
    }

    fn gain_most_common_tribe(
        &mut self,
        count: u8,
        pools: CombatPools<'_>,
        random: &mut TrialRandom,
    ) {
        let mut counts = [0_u8; 11];
        for unit in &self.slots[..self.len()] {
            if unit.is_dead() || unit.tribes == 0 {
                continue;
            }
            for (idx, &(tribe, _)) in Tribe::ALL[..11].iter().enumerate() {
                if unit.is_tribe(tribe) {
                    counts[idx] = counts[idx].saturating_add(1);
                }
            }
        }
        let max_count = counts.iter().copied().max().unwrap_or(0);
        let chosen_tribe = if max_count > 0 {
            let mut ties = [0_usize; 11];
            let mut tie_len = 0;
            for (idx, &c) in counts.iter().enumerate() {
                if c == max_count {
                    ties[tie_len] = idx;
                    tie_len += 1;
                }
            }
            Some(Tribe::ALL[ties[usize::from(random.choose(tie_len as u8))]].0)
        } else {
            None
        };
        for _ in 0..count {
            if let Some(unit) = pick_pool_unit(
                pools.shop,
                |u| chosen_tribe.map_or(u.tribes != 0, |t| u.is_tribe(t)),
                random,
            ) {
                let unit = self.prepare_pool_unit(unit, pools.templates);
                self.add_to_hand(unit, pools);
            }
        }
    }

    fn cast_combat_spell(
        &mut self,
        spell: CombatSpell,
        pools: CombatPools<'_>,
        random: &mut TrialRandom,
        allow_locket: bool,
    ) {
        let static_effects = pools.static_effects[usize::from(self.side_index)];
        let templates = pools.templates;
        let target = match spell {
            CombatSpell::ChefsChoice { target } | CombatSpell::ShiftingTide { target } => {
                Some(target)
            }
            CombatSpell::GoldrinnBlessing
            | CombatSpell::ShinyRing
            | CombatSpell::MightyDragonbreath => None,
        };
        let (board_extra, targeted_extra) = if (self.active_hooks & hooks::SPELL_AURA_OR_EXTRA) != 0
        {
            let be: usize = self.slots[..self.len()]
                .iter()
                .filter(|u| !u.is_dead())
                .map(|u| usize::from(u.tpl(templates).spell_extra_casts))
                .sum();
            let te = if target.is_some() {
                usize::from(
                    self.slots[..self.len()]
                        .iter()
                        .filter(|u| !u.is_dead())
                        .map(|u| u.tpl(templates).targeted_spell_extra_casts)
                        .max()
                        .unwrap_or(0),
                )
            } else {
                0
            };
            (be, te)
        } else {
            (0, 0)
        };
        let tavern_extra = usize::from(static_effects.tavern_spell_extra_casts);
        let repeats = if allow_locket {
            1 + board_extra + targeted_extra + tavern_extra
        } else {
            1
        };
        for _ in 0..repeats {
            self.spells_cast_this_game = self.spells_cast_this_game.saturating_add(1);
            self.tavern_spells_cast_this_game = self.tavern_spells_cast_this_game.saturating_add(1);
            if let Some(target_idx) = target
                && target_idx < self.len()
                && !self.slots[target_idx].is_dead()
                && static_effects.lorewalker_scroll_bonus != (0, 0)
            {
                let (atk, hp) = static_effects.lorewalker_scroll_bonus;
                self.grant_stats(target_idx, i32::from(atk), i32::from(hp), templates);
            }
            for pos in 0..self.len() {
                if !self.slots[pos].is_dead()
                    && let Some((a, h)) = self.slots[pos].tpl(templates).tavern_spell_scaling
                {
                    self.grant_stats(pos, i32::from(a), i32::from(h), templates);
                }
            }
            for pos in 0..usize::from(self.hand_len) {
                if let Some((a, h)) = self.hand[pos].tpl(templates).tavern_spell_scaling {
                    self.grant_hand_stats(pos, i32::from(a), i32::from(h), templates);
                }
            }

            let bonus = self.live_tavern_spell_bonus(templates);
            match spell {
                CombatSpell::GoldrinnBlessing => {
                    self.improve_beasts_wherever(
                        2_i32.saturating_add(bonus.0),
                        2_i32.saturating_add(bonus.1),
                        templates,
                    );
                }
                CombatSpell::ShinyRing => {
                    let atk = 1_i32.saturating_add(bonus.0);
                    let hp = 1_i32.saturating_add(bonus.1);
                    for pos in 0..self.len() {
                        if !self.slots[pos].is_dead() {
                            self.grant_stats(pos, atk, hp, templates);
                        }
                    }
                }
                CombatSpell::ChefsChoice { target: target_idx } => {
                    if target_idx < self.len() && !self.slots[target_idx].is_dead() {
                        let target_tribes = self.slots[target_idx].tribes;
                        if target_tribes != 0 {
                            let is_all = target_tribes & Tribe::All.bit() != 0;
                            if let Some(unit) = pick_pool_unit(
                                pools.shop,
                                |u| {
                                    if is_all {
                                        u.tribes != 0
                                    } else {
                                        (u.tribes & target_tribes) != 0
                                    }
                                },
                                random,
                            ) {
                                let unit = self.prepare_pool_unit(unit, templates);
                                self.add_to_hand(unit, pools);
                            }
                        }
                    }
                }
                CombatSpell::MightyDragonbreath => {
                    let base_atk = 3_i32.saturating_add(bonus.0);
                    let base_hp = 2_i32.saturating_add(bonus.1);
                    for index in 0..self.len() {
                        if self.slots[index].is_dead() {
                            continue;
                        }
                        let dragon = self.slots[index].is_tribe(Tribe::Dragon);
                        let shielded = self.slots[index].has(Keyword::DivineShield, templates);
                        let mult = 1 + i32::from(dragon) + i32::from(shielded);
                        self.grant_stats(
                            index,
                            base_atk.saturating_mul(mult),
                            base_hp.saturating_mul(mult),
                            templates,
                        );
                    }
                }
                CombatSpell::ShiftingTide { target: target_idx } => {
                    if target_idx < self.len() && !self.slots[target_idx].is_dead() {
                        let atk = 1_i32.saturating_add(bonus.0);
                        let hp = 1_i32.saturating_add(bonus.1);
                        let times = if self.slots[target_idx].is_tribe(Tribe::Naga) {
                            4
                        } else {
                            2
                        };
                        for _ in 0..times {
                            self.grant_stats(target_idx, atk, hp, templates);
                        }
                    }
                }
            }

            let mut warband_buff = (0_i32, 0_i32);
            let mut ds_attack = 0_i32;
            let mut undead_atk = 0_u32;
            let mut deity_buff = (0_u16, 0_u16);
            if (self.active_hooks & hooks::TAVERN_SPELL_CAST) != 0 {
                for pos in 0..self.len() {
                    if self.slots[pos].is_dead() {
                        continue;
                    }
                    match self.slots[pos].tpl(templates).on_tavern_spell_cast {
                        Some(OnTavernSpellEffect::BuffPirates { attack, health }) => {
                            for index in 0..self.len() {
                                if !self.slots[index].is_dead()
                                    && self.slots[index].is_tribe(Tribe::Pirate)
                                {
                                    self.grant_stats(
                                        index,
                                        i32::from(attack),
                                        i32::from(health),
                                        templates,
                                    );
                                }
                            }
                        }
                        Some(OnTavernSpellEffect::BuffWarband {
                            attack,
                            health,
                            repeats,
                        }) => {
                            let rep = i32::from(repeats.get());
                            warband_buff.0 = warband_buff.0.saturating_add(i32::from(attack) * rep);
                            warband_buff.1 = warband_buff.1.saturating_add(i32::from(health) * rep);
                        }
                        Some(OnTavernSpellEffect::BuffDivineShieldMinions { attack }) => {
                            ds_attack = ds_attack.saturating_add(i32::from(attack));
                        }
                        Some(OnTavernSpellEffect::ImproveUndeadAttack { attack }) => {
                            undead_atk = undead_atk.saturating_add(u32::from(attack));
                        }
                        Some(OnTavernSpellEffect::BuffSelfAndDeity { attack, health }) => {
                            let a = i32::from(attack);
                            let h = i32::from(health);
                            self.grant_stats(pos, a, h, templates);
                            if static_effects.mindslasher_adjacent {
                                if pos > 0 && !self.slots[pos - 1].is_dead() {
                                    self.grant_stats(pos - 1, a, h, templates);
                                }
                                if pos + 1 < self.len() && !self.slots[pos + 1].is_dead() {
                                    self.grant_stats(pos + 1, a, h, templates);
                                }
                            }
                            deity_buff.0 = deity_buff.0.saturating_add(attack);
                            deity_buff.1 = deity_buff.1.saturating_add(health);
                        }
                        Some(OnTavernSpellEffect::BuffWarbandAndDeity { attack, health }) => {
                            warband_buff.0 = warband_buff.0.saturating_add(i32::from(attack));
                            warband_buff.1 = warband_buff.1.saturating_add(i32::from(health));
                            deity_buff.0 = deity_buff.0.saturating_add(attack);
                            deity_buff.1 = deity_buff.1.saturating_add(health);
                        }
                        None => {}
                    }
                }
            }
            if static_effects.bewitched_ribbon_bonus != (0, 0) {
                warband_buff.0 = warband_buff
                    .0
                    .saturating_add(i32::from(static_effects.bewitched_ribbon_bonus.0));
                warband_buff.1 = warband_buff
                    .1
                    .saturating_add(i32::from(static_effects.bewitched_ribbon_bonus.1));
            }
            if warband_buff != (0, 0) {
                for pos in 0..self.len() {
                    if !self.slots[pos].is_dead() {
                        self.grant_stats(pos, warband_buff.0, warband_buff.1, templates);
                    }
                }
            }
            if ds_attack > 0 {
                let ds_hp = if static_effects.czarina_gives_health {
                    ds_attack
                } else {
                    0
                };
                for pos in 0..self.len() {
                    if !self.slots[pos].is_dead()
                        && self.slots[pos].has(Keyword::DivineShield, templates)
                    {
                        self.grant_stats(pos, ds_attack, ds_hp, templates);
                    }
                }
            }
            undead_atk =
                undead_atk.saturating_add(u32::from(static_effects.comfy_coffin_undead_attack));
            self.improve_undead_attack(undead_atk);
            if static_effects.miniature_ship_bonus != (0, 0) {
                let (atk, hp) = static_effects.miniature_ship_bonus;
                for pos in 0..self.len() {
                    if !self.slots[pos].is_dead() && self.slots[pos].is_tribe(Tribe::Pirate) {
                        self.grant_stats(pos, i32::from(atk), i32::from(hp), templates);
                    }
                }
            }
            if static_effects.wizards_pipe_bonus != (0, 0) {
                let (atk, hp) = static_effects.wizards_pipe_bonus;
                for pos in 0..self.len() {
                    if !self.slots[pos].is_dead() && self.slots[pos].tribes == 0 {
                        self.grant_stats(pos, i32::from(atk), i32::from(hp), templates);
                    }
                }
            }
            deity_buff.0 = deity_buff
                .0
                .saturating_add(static_effects.corrupted_baton_bonus.0);
            deity_buff.1 = deity_buff
                .1
                .saturating_add(static_effects.corrupted_baton_bonus.1);
            self.buff_deity_stats(deity_buff.0, deity_buff.1, templates);
            if static_effects.bluegill_flippers_bonus != (0, 0) {
                let (atk, hp) = static_effects.bluegill_flippers_bonus;
                if let Some(first_alive) =
                    self.slots[..self.len()].iter().position(|u| !u.is_dead())
                {
                    self.grant_stats(first_alive, i32::from(atk), i32::from(hp), templates);
                }
                if self.hand_len > 0 {
                    self.grant_hand_stats(0, i32::from(atk), i32::from(hp), templates);
                }
            }
            if static_effects.flighty_portrait_bonus != (0, 0) {
                let (atk, hp) = static_effects.flighty_portrait_bonus;
                for pos in 0..self.len() {
                    if !self.slots[pos].is_dead() && self.slots[pos].tpl(templates).is_flighty_scout
                    {
                        self.grant_stats(pos, i32::from(atk), i32::from(hp), templates);
                    }
                }
                for pos in 0..usize::from(self.hand_len) {
                    if self.hand[pos].tpl(templates).is_flighty_scout {
                        self.grant_hand_stats(pos, i32::from(atk), i32::from(hp), templates);
                    }
                }
            }
            if self.tide_raiser_portrait_charges > 0 {
                self.tide_raiser_portrait_charges -= 1;
                self.trigger_non_minion_hand_add(templates);
            }
            if allow_locket
                && static_effects.lovely_locket
                && let Some(origin) = target
            {
                let mut candidates = [0_usize; MAX_BOARD_SIZE];
                let mut count = 0;
                for (pos, unit) in self.slots[..self.len()].iter().enumerate() {
                    if pos != origin && !unit.is_dead() {
                        candidates[count] = pos;
                        count += 1;
                    }
                }
                if count > 0 {
                    let other = candidates[usize::from(random.choose(count as u8))];
                    let bounced = match spell {
                        CombatSpell::ChefsChoice { .. } => {
                            CombatSpell::ChefsChoice { target: other }
                        }
                        CombatSpell::ShiftingTide { .. } => {
                            CombatSpell::ShiftingTide { target: other }
                        }
                        other_spell => other_spell,
                    };
                    self.cast_combat_spell(bounced, pools, random, false);
                }
            }
        }
    }

    fn magnetize_random_volumizer(
        &mut self,
        exclude: Option<usize>,
        count: usize,
        templates: &[UnitTemplate],
        random: &mut TrialRandom,
    ) {
        for target in self.tribe_targets(Tribe::Mech, exclude, count, random) {
            let (base_a, base_h, step_a, step_h) = match random.choose(3) {
                0 => (3_i32, 1_i32, 3_i32, 0_i32),
                1 => (1_i32, 3_i32, 0_i32, 3_i32),
                _ => (3_i32, 3_i32, 1_i32, 1_i32),
            };
            let atk = base_a.saturating_add(self.volumizer_bonus.0);
            let hp = base_h.saturating_add(self.volumizer_bonus.1);
            self.grant_stats(target, atk, hp, templates);
            self.volumizer_bonus.0 = self.volumizer_bonus.0.saturating_add(step_a);
            self.volumizer_bonus.1 = self.volumizer_bonus.1.saturating_add(step_h);
            if (self.active_hooks & hooks::VOLUMIZER) != 0 {
                for pos in 0..self.len() {
                    if !self.slots[pos].is_dead() && self.slots[pos].tpl(templates).is_volumizer {
                        self.grant_stats(pos, step_a, step_h, templates);
                    }
                }
            }
        }
    }

    fn make_automaton(&self, golden: bool) -> Unit {
        let (base_a, base_h, step_a, step_h) = if golden {
            (6_i32, 8_i32, 8_u32, 4_u32)
        } else {
            (3_i32, 4_i32, 4_u32, 2_u32)
        };
        let prior = self.automaton_count;
        let atk =
            base_a.saturating_add(i32::try_from(step_a.saturating_mul(prior)).unwrap_or(i32::MAX));
        let hp =
            base_h.saturating_add(i32::try_from(step_h.saturating_mul(prior)).unwrap_or(i32::MAX));
        let mut unit = Unit {
            attack: atk,
            reborn_attack: base_a,
            health: hp,
            tier_and_dr_len: 2,
            tribes: Tribe::Mech.bit(),
            template: if golden {
                TPL_AUTOMATON_GOLDEN
            } else {
                TPL_AUTOMATON
            },
            ..Unit::default()
        };
        unit.set_bit(ubits::GOLDEN, golden);
        unit
    }

    fn trigger_unit_battlecry(
        &mut self,
        unit_pos: usize,
        pools: CombatPools<'_>,
        random: &mut TrialRandom,
    ) {
        if unit_pos >= self.len() || self.slots[unit_pos].is_dead() {
            return;
        }
        let templates = pools.templates;
        let static_effects = pools.static_effects[usize::from(self.side_index)];
        let unit = self.slots[unit_pos];
        let tpl = unit.tpl(templates);
        let brann_extra = if (self.active_hooks & hooks::BATTLECRY_LISTENER) != 0 {
            self.slots[..self.len()]
                .iter()
                .filter(|u| !u.is_dead())
                .map(|u| u.tpl(templates).battlecry_extra_triggers)
                .max()
                .unwrap_or(0)
        } else {
            0
        };
        let dragon_extra = if unit.is_tribe(Tribe::Dragon) {
            static_effects.dragons_battlecry_extra
        } else {
            0
        };
        let repeats = 1
            + usize::from(brann_extra)
            + usize::from(dragon_extra)
            + usize::from(static_effects.extra_battlecry_triggers);
        for _ in 0..repeats {
            match tpl.battlecry_effect {
                Some(BattlecryEffect::BuffOtherTribe {
                    tribe,
                    attack,
                    health,
                }) => {
                    for pos in 0..self.len() {
                        if !self.slots[pos].is_dead()
                            && self.slots[pos].serial != unit.serial
                            && self.slots[pos].is_tribe(tribe)
                        {
                            self.grant_stats(pos, i32::from(attack), i32::from(health), templates);
                        }
                    }
                }
                Some(BattlecryEffect::BuffOtherMinions { attack, health }) => {
                    self.buff_other_minions(
                        unit.serial,
                        i32::from(attack),
                        i32::from(health),
                        templates,
                    );
                }
                Some(BattlecryEffect::BuffWhelpsThisGame { attack, health }) => {
                    self.buff_whelps_this_game(i32::from(attack), i32::from(health), templates);
                }
                Some(BattlecryEffect::BuffDeity { attack, health }) => {
                    self.buff_deity_stats(attack, health, templates);
                }
                Some(BattlecryEffect::GainHandCards { count }) => {
                    for _ in 0..count.get() {
                        self.trigger_non_minion_hand_add(templates);
                    }
                }
                Some(BattlecryEffect::GainRandomTier6 { count }) => {
                    self.gain_random_tier6(count.get(), pools, random);
                }
                Some(BattlecryEffect::GainRandomChromadrake { count }) => {
                    self.gain_random_chromadrake(count.get(), pools, random);
                }
                Some(BattlecryEffect::NoOp) | None => {}
            }
            self.trigger_battlecry(pools);
        }
    }

    fn add_to_hand(&mut self, unit: Unit, pools: CombatPools<'_>) -> bool {
        self.add_to_hand_owned(unit, 0, pools)
    }

    fn add_to_hand_owned(
        &mut self,
        mut unit: Unit,
        owner_serial: u16,
        pools: CombatPools<'_>,
    ) -> bool {
        let idx = usize::from(self.hand_len);
        if idx >= MAX_HAND_SIZE {
            return false;
        }
        let static_effects = pools.static_effects[usize::from(self.side_index)];
        let templates = pools.templates;
        self.apply_tribe_auras(&mut unit, static_effects, templates);
        if self.beast_aura_in_hand != (0, 0) && unit.is_tribe(Tribe::Beast) {
            unit.add_stats(self.beast_aura_in_hand.0, self.beast_aura_in_hand.1);
        }
        self.hand[idx] = unit;
        self.hand_owners[idx] = owner_serial;
        self.hand_len += 1;
        if static_effects.trusty_crowbar_buff > 0 && unit.is_tribe(Tribe::Pirate) && self.len() > 0
        {
            let buff = i32::from(static_effects.trusty_crowbar_buff);
            if let Some(first_alive) = self.slots[..self.len()].iter().position(|u| !u.is_dead()) {
                self.grant_stats(first_alive, buff, buff, templates);
            }
        }
        self.trigger_hand_add_listeners(templates);
        true
    }

    fn buff_other_minions(
        &mut self,
        source_serial: u16,
        attack: i32,
        health: i32,
        templates: &[UnitTemplate],
    ) {
        for pos in 0..self.len() {
            if !self.slots[pos].is_dead() && self.slots[pos].serial != source_serial {
                self.grant_stats(pos, attack, health, templates);
            }
        }
    }

    fn adjacent_living_slots(&self, source_serial: u16, insert_pos: usize) -> ([usize; 2], usize) {
        let len = self.len();
        let mut out = [0_usize; 2];
        let mut count = 0_usize;
        let (left_idx, right_idx) = if let Some(pos) = self.slots[..len]
            .iter()
            .position(|u| u.serial == source_serial)
        {
            (pos.checked_sub(1), pos + 1)
        } else {
            (insert_pos.checked_sub(1), insert_pos)
        };
        if let Some(left) = left_idx
            && left < len
            && !self.slots[left].is_dead()
        {
            out[count] = left;
            count += 1;
        }
        if right_idx < len && !self.slots[right_idx].is_dead() {
            out[count] = right_idx;
            count += 1;
        }
        (out, count)
    }

    fn deathrattle_repeats(
        &self,
        static_effects: &StaticEffects,
        templates: &[UnitTemplate],
    ) -> u16 {
        let extra = if (self.active_hooks & hooks::EXTRA_DEATHRATTLE) != 0 {
            self.slots[..self.len()]
                .iter()
                .filter(|u| !u.is_dead())
                .map(|u| u.tpl(templates).deathrattle_extra_triggers)
                .map(u16::from)
                .sum::<u16>()
        } else {
            0
        };
        1 + u16::from(static_effects.extra_deathrattle_triggers) + extra
    }

    fn make_flourishing_frostling(&self) -> Unit {
        let atk = 2_i32.saturating_add(
            i32::try_from(self.elementals_played.saturating_mul(2)).unwrap_or(i32::MAX),
        );
        let hp = 1_i32.saturating_add(i32::try_from(self.elementals_played).unwrap_or(i32::MAX));
        Unit {
            attack: atk,
            reborn_attack: atk,
            health: hp,
            tier_and_dr_len: 5,
            tribes: Tribe::Elemental.bit(),
            ..Unit::default()
        }
    }

    fn make_scallywag(golden: bool, granted_drs: &[GrantedDeathrattleKind]) -> Unit {
        let (atk, hp) = if golden { (6, 2) } else { (3, 1) };
        let mut token = Unit {
            attack: atk,
            reborn_attack: atk,
            health: hp,
            tier_and_dr_len: 1,
            tribes: Tribe::Pirate.bit(),
            ..Unit::default()
        };
        token.set_bit(ubits::GOLDEN, golden);
        let dr_id = find_granted_dr_id(granted_drs, GrantedDeathrattleKind::SkyPirate { golden });
        if dr_id != 0 {
            token.granted_drs[0] = dr_id;
            token.set_granted_dr_len(1);
        }
        token
    }

    fn trigger_battlecry(&mut self, pools: CombatPools<'_>) {
        let templates = pools.templates;
        let static_effects = pools.static_effects[usize::from(self.side_index)];
        if (self.active_hooks & hooks::BATTLECRY_LISTENER) != 0 {
            for idx in 0..self.len() {
                if self.slots[idx].is_dead() {
                    continue;
                }
                if let Some(OnBattlecryEffect::BuffTribe {
                    tribe,
                    attack,
                    health,
                }) = self.slots[idx].tpl(templates).on_battlecry_triggered
                {
                    for target in 0..self.len() {
                        if !self.slots[target].is_dead() && self.slots[target].is_tribe(tribe) {
                            self.grant_stats(
                                target,
                                i32::from(attack),
                                i32::from(health),
                                templates,
                            );
                        }
                    }
                }
            }
        }
        if static_effects.dragon_skull_buff > 0 {
            let buff = i32::from(static_effects.dragon_skull_buff);
            let left = self.slots[..self.len()].iter().position(|u| !u.is_dead());
            let right = self.slots[..self.len()].iter().rposition(|u| !u.is_dead());
            if let Some(l) = left {
                self.grant_stats(l, buff, buff, templates);
            }
            if let Some(r) = right
                && Some(r) != left
            {
                self.grant_stats(r, buff, buff, templates);
            }
        }
    }

    /// Inserts a newly summoned minion during combat and resolves `Whenever`/`After` summon hooks.
    fn insert(&mut self, position: usize, mut unit: Unit, pools: CombatPools<'_>) -> Option<usize> {
        let templates = pools.templates;
        let static_effects = pools.static_effects[usize::from(self.side_index)];
        if self.len() == MAX_BOARD_SIZE {
            if unit.is_tribe(Tribe::Undead) && (self.active_hooks & hooks::SUMMON) != 0 {
                for index in 0..self.len() {
                    if !self.slots[index].is_dead()
                        && let Some(OnSummonEffect::BuffSelfOnUndeadSummon { scale }) =
                            self.slots[index].tpl(templates).on_summon
                    {
                        let gain = 9 * i32::from(scale.get());
                        self.grant_stats(index, gain, gain, templates);
                    }
                }
            }
            if (self.active_hooks & hooks::EXCESS_SUMMON) != 0 {
                for index in 0..self.len() {
                    if self.slots[index].is_dead() {
                        continue;
                    }
                    match self.slots[index].tpl(templates).on_excess_summon {
                        Some(crate::OnExcessSummonEffect::BuffWarband { attack, health }) => {
                            for pos in 0..self.len() {
                                if !self.slots[pos].is_dead() {
                                    self.grant_stats(
                                        pos,
                                        i32::from(attack),
                                        i32::from(health),
                                        templates,
                                    );
                                }
                            }
                        }
                        Some(crate::OnExcessSummonEffect::BuffHighestHealthAlly {
                            attack,
                            health,
                        }) => {
                            if let Some(pos) = self.slots[..self.len()]
                                .iter()
                                .enumerate()
                                .filter(|(_, target)| !target.is_dead())
                                .max_by_key(|(idx, target)| {
                                    (target.health, std::cmp::Reverse(*idx))
                                })
                                .map(|(idx, _)| idx)
                            {
                                self.grant_stats(
                                    pos,
                                    i32::from(attack),
                                    i32::from(health),
                                    templates,
                                );
                            }
                        }
                        None => {}
                    }
                }
            }
            let overflow_atk = static_effects.overflow_attack_buff;
            if overflow_atk > 0 {
                for idx in 0..self.len() {
                    if !self.slots[idx].is_dead() {
                        self.grant_stats(idx, i32::from(overflow_atk), 0, templates);
                    }
                }
            }
            return None;
        }
        self.apply_tribe_auras(&mut unit, static_effects, templates);
        unit.apply_combat_aura(static_effects.combat_aura, templates);
        if static_effects.sprout {
            let sprout_mult = u16::from(1 + static_effects.hero_power_extra_triggers);
            unit.buff(
                1_u16.saturating_mul(sprout_mult),
                2_u16.saturating_mul(sprout_mult),
            );
            unit.add_flag_bits(Keyword::Taunt.bit());
        }
        if self.reinforced_shield_charges > 0 {
            self.reinforced_shield_charges -= 1;
            unit.grant_divine_shield();
        }
        if self.tumbling_disaster_bonus != (0, 0) {
            unit.buff(
                self.tumbling_disaster_bonus.0,
                self.tumbling_disaster_bonus.1,
            );
        }
        if self.minion_aura_attack > 0 {
            unit.add_stats(self.minion_aura_attack, 0);
        }
        if (self.active_hooks & hooks::OTHER_TRIBE_ATTACK_AURA) != 0 {
            let len = self.len();
            for slot in self.slots[..len].iter().filter(|slot| !slot.is_dead()) {
                let tpl = slot.tpl(templates);
                if let Some((tribe, atk)) = tpl.other_tribe_attack_aura
                    && unit.is_tribe(tribe)
                {
                    let mult = if slot.bit(ubits::GOLDEN) && !tpl.was_golden {
                        2
                    } else {
                        1
                    };
                    unit.attack = unit
                        .attack
                        .saturating_add(i32::from(atk).saturating_mul(mult));
                }
            }
        }
        {
            let inserted_tpl = unit.tpl(templates);
            if let Some((tribe, atk)) = inserted_tpl.other_tribe_attack_aura {
                let mult = if unit.bit(ubits::GOLDEN) && !inserted_tpl.was_golden {
                    2
                } else {
                    1
                };
                let delta = i32::from(atk).saturating_mul(mult);
                let len = self.len();
                for slot in self.slots[..len].iter_mut().filter(|slot| !slot.is_dead()) {
                    if slot.is_tribe(tribe) {
                        slot.attack = slot.attack.saturating_add(delta);
                    }
                }
            }
        }
        let is_beast = unit.is_tribe(Tribe::Beast);
        if is_beast {
            if self.beast_aura_attack > 0 || self.beast_aura_health > 0 {
                unit.add_stats(self.beast_aura_attack, self.beast_aura_health);
            }
            if self.fang_anklet_bonus != (0, 0) {
                unit.buff(self.fang_anklet_bonus.0, self.fang_anklet_bonus.1);
                let step = u16::from(static_effects.fang_anklet_stacks.max(1));
                self.fang_anklet_bonus.0 = self.fang_anklet_bonus.0.saturating_add(step);
                self.fang_anklet_bonus.1 = self.fang_anklet_bonus.1.saturating_add(step);
            }
            if static_effects.mama_bear_beasts > 0 {
                unit.buff(
                    static_effects.mama_bear_beasts,
                    static_effects.mama_bear_beasts,
                );
            }
            // "Whenever you summon a Beast" triggers (e.g., Lurking Leviathan, Timewarped Jungle King) resolve before "After" multipliers.
            if (self.active_hooks & hooks::SUMMON) != 0 {
                let len = self.len();
                for slot in self.slots[..len].iter_mut().filter(|slot| !slot.is_dead()) {
                    match slot.tpl(templates).on_summon {
                        Some(OnSummonEffect::LurkingLeviathan { step, .. }) => {
                            unit.add_stats(slot.mut_a, 0);
                            slot.mut_a = slot.mut_a.saturating_add(i32::from(step));
                        }
                        Some(OnSummonEffect::BuffSummonedTribe {
                            tribe,
                            attack,
                            health,
                        }) if unit.is_tribe(tribe) => {
                            unit.add_stats(i32::from(attack), i32::from(health));
                        }
                        _ => {}
                    }
                }
            }
        } else if (self.active_hooks & hooks::SUMMON) != 0 {
            let len = self.len();
            for slot in self.slots[..len].iter().filter(|slot| !slot.is_dead()) {
                if let Some(OnSummonEffect::BuffSummonedTribe {
                    tribe,
                    attack,
                    health,
                }) = slot.tpl(templates).on_summon
                    && unit.is_tribe(tribe)
                {
                    unit.add_stats(i32::from(attack), i32::from(health));
                }
            }
        }
        if unit.is_tribe(Tribe::Aberration) && self.active_hooks & hooks::SUMMON != 0 {
            for index in 0..self.len() {
                if self.slots[index].is_dead() {
                    continue;
                }
                match self.slots[index].tpl(templates).on_summon {
                    Some(OnSummonEffect::BuffSummonedAberrationByDiscards {
                        base,
                        per_discard,
                    }) => {
                        let bonus = scaled_stat(base, per_discard, self.discarded_this_game);
                        unit.add_stats(bonus, 0);
                    }
                    Some(OnSummonEffect::BuffSelfAndDeityOnAberration { attack, health }) => {
                        self.grant_stats(index, i32::from(attack), i32::from(health), templates);
                        self.buff_deity_stats(attack, health, templates);
                    }
                    _ => {}
                }
            }
        }
        let unit_is_automaton = unit.tpl(templates).is_automaton;
        if unit_is_automaton {
            self.automaton_count = self.automaton_count.saturating_add(1);
            self.automaton_bonus_gained_in_combat.0 =
                self.automaton_bonus_gained_in_combat.0.saturating_add(4);
            self.automaton_bonus_gained_in_combat.1 =
                self.automaton_bonus_gained_in_combat.1.saturating_add(2);
            if (self.active_hooks & hooks::AUTOMATON) != 0 {
                for pos in 0..self.len() {
                    if !self.slots[pos].is_dead() && self.slots[pos].tpl(templates).is_automaton {
                        let (ba, bh) = if self.slots[pos].bit(ubits::GOLDEN) {
                            (8, 4)
                        } else {
                            (4, 2)
                        };
                        self.grant_stats(pos, ba, bh, templates);
                    }
                }
            }
        }
        let inserted = self.insert_raw(position, unit, templates)?;
        let summoned_serial = self.slots[inserted].serial;
        if self.slots[inserted].tpl(templates).start_of_combat_rule
            == Some(StartOfCombatRule::PrototypeBuilder)
        {
            self.push_space_summon(SpaceSummon::PrototypeAutomaton {
                builder_serial: summoned_serial,
            });
        }
        let summoned_tier = self.slots[inserted].tier();
        let summoned_is_whelp = self.slots[inserted].tpl(templates).is_whelp;
        if summoned_is_whelp && (self.active_hooks & hooks::SUMMON) != 0 {
            for idx in 0..self.len() {
                if !self.slots[idx].is_dead()
                    && self.slots[idx].serial != summoned_serial
                    && let Some(OnSummonEffect::ManyWhelps { attack, health }) =
                        self.slots[idx].tpl(templates).on_summon
                {
                    self.grant_stats(idx, i32::from(attack), i32::from(health), templates);
                }
            }
        }
        if self.twin_lanterns_charges > 0 && !self.bbit(bbits::FIRST_SUMMON_CAPTURED) {
            self.set_bbit(bbits::FIRST_SUMMON_CAPTURED, true);
            if let Some(saved_idx) = self.save_unit(self.slots[inserted]) {
                for _ in 0..self.twin_lanterns_charges {
                    self.push_space_summon(SpaceSummon::SavedExactCopy { saved_idx });
                }
            }
        }
        if static_effects.bassgill_portrait && self.slots[inserted].is_tribe(Tribe::Murloc) {
            self.grant_bonus_keyword_depth(inserted, Keyword::DivineShield, templates, None, 0);
        }
        if static_effects.blingtron_sunglasses && self.slots[inserted].is_tribe(Tribe::Mech) {
            if !self.slots[inserted].has(Keyword::DivineShield, templates) {
                self.grant_bonus_keyword_depth(inserted, Keyword::DivineShield, templates, None, 0);
            } else {
                let len = self.len();
                if let Some(pos) = self.slots[..len].iter().position(|u| {
                    !u.is_dead()
                        && u.is_tribe(Tribe::Mech)
                        && !u.has(Keyword::DivineShield, templates)
                }) {
                    self.grant_bonus_keyword_depth(pos, Keyword::DivineShield, templates, None, 0);
                }
            }
        }
        if self.slots[inserted].is_tribe(Tribe::Undead) && (self.active_hooks & hooks::SUMMON) != 0
        {
            for index in 0..self.len() {
                if !self.slots[index].is_dead()
                    && let Some(OnSummonEffect::BuffSelfOnUndeadSummon { scale }) =
                        self.slots[index].tpl(templates).on_summon
                {
                    let gain = 3 * i32::from(scale.get());
                    self.grant_stats(index, gain, gain, templates);
                }
            }
        }
        if self.slots[inserted].is_tribe(Tribe::Mech) && (self.active_hooks & hooks::SUMMON) != 0 {
            for index in 0..self.len() {
                if !self.slots[index].is_dead()
                    && self.slots[index].serial != summoned_serial
                    && let Some(OnSummonEffect::DeflectOBot { attack }) =
                        self.slots[index].tpl(templates).on_summon
                {
                    self.grant_stats(index, i32::from(attack), 0, templates);
                    self.grant_bonus_keyword_depth(
                        index,
                        Keyword::DivineShield,
                        templates,
                        None,
                        0,
                    );
                }
            }
        }
        let mut kodo_buff = (0_i32, 0_i32);
        let mut tier_summon_buff = (0_i32, 0_i32);
        let mut tamuzo_mult = 1_i32;
        if (self.active_hooks & hooks::SUMMON) != 0 {
            let len = self.len();
            for slot in &mut self.slots[..len] {
                if slot.is_dead() || slot.serial == summoned_serial {
                    continue;
                }
                match slot.tpl(templates).on_summon {
                    Some(OnSummonEffect::StalwartKodo { multiplier, .. }) if slot.mut_b > 0 => {
                        slot.mut_b -= 1;
                        let mult = i32::from(multiplier.get());
                        let max_hp = slot.health.saturating_add(slot.damage).max(0);
                        kodo_buff.0 = kodo_buff
                            .0
                            .saturating_add(slot.attack.max(0).saturating_mul(mult));
                        kodo_buff.1 = kodo_buff.1.saturating_add(max_hp.saturating_mul(mult));
                    }
                    Some(OnSummonEffect::BabyYShaarj { attack, health })
                        if summoned_tier == self.tier =>
                    {
                        tier_summon_buff.0 = tier_summon_buff.0.saturating_add(i32::from(attack));
                        tier_summon_buff.1 = tier_summon_buff.1.saturating_add(i32::from(health));
                    }
                    Some(OnSummonEffect::BuffWarband { attack, health }) => {
                        tier_summon_buff.0 = tier_summon_buff.0.saturating_add(i32::from(attack));
                        tier_summon_buff.1 = tier_summon_buff.1.saturating_add(i32::from(health));
                    }
                    Some(OnSummonEffect::Tamuzo { multiplier }) => {
                        tamuzo_mult = tamuzo_mult.saturating_mul(i32::from(multiplier.get()));
                    }
                    _ => {}
                }
            }
        }
        if kodo_buff != (0, 0) {
            self.grant_stats(inserted, kodo_buff.0, kodo_buff.1, templates);
        }
        if tamuzo_mult > 1 {
            let atk_gain = self.slots[inserted].attack.saturating_mul(tamuzo_mult - 1);
            let hp_gain = self.slots[inserted].health.saturating_mul(tamuzo_mult - 1);
            self.grant_stats(inserted, atk_gain, hp_gain, templates);
        }
        if tier_summon_buff != (0, 0) {
            for idx in 0..self.len() {
                if !self.slots[idx].is_dead() {
                    self.grant_stats(idx, tier_summon_buff.0, tier_summon_buff.1, templates);
                }
            }
        }
        if is_beast {
            let mut multiplier: i32 = 1;
            if (self.active_hooks & hooks::SUMMON) != 0 {
                for slot in &self.slots[..self.len()] {
                    if !slot.is_dead()
                        && slot.serial != summoned_serial
                        && let Some(OnSummonEffect::BananaSlamma { multiplier: mult }) =
                            slot.tpl(templates).on_summon
                    {
                        multiplier = multiplier.saturating_mul(i32::from(mult.get()));
                    }
                }
            }
            for _ in 0..static_effects.slamma_sticker_count {
                multiplier = multiplier.saturating_mul(2);
            }
            if multiplier > 1 {
                let target = &mut self.slots[inserted];
                target.attack = target.attack.saturating_mul(multiplier);
                if target.check_attack_threshold()
                    && (self.active_hooks & hooks::BONUS_KEYWORD_GAINED) != 0
                {
                    self.notify_bonus_keyword_gained(templates, None, 0);
                }
            }
        }
        if self.len() == MAX_BOARD_SIZE && (self.active_hooks & hooks::COMBAT_MISSION) != 0 {
            let len = self.len();
            for idx in 0..len {
                self.advance_mission(
                    idx,
                    crate::CombatMissionEvent::WarbandFilled,
                    1,
                    pools,
                    false,
                );
            }
        }
        Some(inserted)
    }

    fn make_beetle(&self, taunt: bool) -> Unit {
        let attack = add_attack(2, self.beetle_attack_bonus);
        let health = add_attack(2, self.beetle_health_bonus);
        let flags = if taunt { Keyword::Taunt.bit() } else { 0 };
        let mut unit = Unit {
            attack,
            reborn_attack: attack,
            health,
            tier_and_dr_len: 1,
            tribes: Tribe::Beast.bit(),
            template: TPL_BEETLE,
            ..Unit::default()
        };
        unit.set_flags(flags);
        unit.set_initial_flags(flags);
        unit
    }

    fn improve_beetles(&mut self, attack: u16, health: u16, templates: &[UnitTemplate]) {
        self.beetle_attack_bonus = self.beetle_attack_bonus.saturating_add(u32::from(attack));
        self.beetle_health_bonus = self.beetle_health_bonus.saturating_add(u32::from(health));
        for idx in 0..self.len() {
            if !self.slots[idx].is_dead() && self.slots[idx].tpl(templates).is_beetle {
                self.grant_stats(idx, i32::from(attack), i32::from(health), templates);
            }
        }
    }

    fn trigger_on_reborn(&mut self, reborn_index: usize, pools: CombatPools<'_>) {
        let templates = pools.templates;
        let static_effects = pools.static_effects[usize::from(self.side_index)];
        let reborn_serial = self.slots[reborn_index].serial;
        let reborn_attack = self.slots[reborn_index].attack.max(0);
        if (self.active_hooks & hooks::REBORN) != 0 {
            for index in 0..self.len() {
                if self.slots[index].is_dead() || self.slots[index].serial == reborn_serial {
                    continue;
                }
                match self.slots[index].tpl(templates).on_reborn {
                    Some(OnRebornEffect::SnazzyPhantom { multiplier }) => {
                        let gain = reborn_attack.saturating_mul(i32::from(multiplier.get()));
                        if let Some(target_idx) = self.slots[..self.len()]
                            .iter()
                            .rposition(|unit| !unit.is_dead() && unit.is_tribe(Tribe::Undead))
                        {
                            self.grant_stats(target_idx, gain, gain, templates);
                        }
                    }
                    Some(OnRebornEffect::BarrierBanshee { attack, health }) => {
                        self.grant_bonus_keyword_depth(
                            index,
                            Keyword::DivineShield,
                            templates,
                            None,
                            0,
                        );
                        self.grant_stats(index, i32::from(attack), i32::from(health), templates);
                    }
                    Some(OnRebornEffect::Arfus { multiplier }) => {
                        let gain = self.slots[index]
                            .attack
                            .max(0)
                            .saturating_mul(i32::from(multiplier.get()));
                        self.grant_stats(reborn_index, gain, 0, templates);
                    }
                    Some(OnRebornEffect::BuffWarband { attack, health }) => {
                        let atk = i32::from(attack);
                        let hp = i32::from(health);
                        for pos in 0..self.len() {
                            if !self.slots[pos].is_dead() {
                                self.grant_stats(pos, atk, hp, templates);
                            }
                        }
                    }
                    None => {}
                }
            }
        }
        if self.deathtouch_apple_charges > 0
            && !self.slots[reborn_index].is_dead()
            && self.slots[reborn_index].is_tribe(Tribe::Undead)
        {
            self.deathtouch_apple_charges -= 1;
            self.slots[reborn_index].add_flag_bits(Keyword::Reborn.bit());
        }
        if static_effects.deathwhisper_sticker_bonus != (0, 0) {
            let (atk, hp) = static_effects.deathwhisper_sticker_bonus;
            for idx in 0..self.len() {
                if !self.slots[idx].is_dead() {
                    self.grant_stats(idx, i32::from(atk), i32::from(hp), templates);
                }
            }
        }
        if self.funeral_wreath_charges > 0 && !self.slots[reborn_index].is_dead() {
            self.funeral_wreath_charges -= 1;
            let source = self.slots[reborn_index];
            let tpl = source.tpl(templates);
            let mut plain_copy = Unit {
                attack: tpl.base_attack,
                reborn_attack: tpl.base_attack,
                health: tpl.base_health.max(1),
                drs: source.drs,
                template: source.template,
                tribes: source.tribes,
                tier_and_dr_len: (source.dr_len() << 3) | source.tier(),
                dr_overflow_slot: (source.dr_overflow_slot & 0x0F) | 0xF0,
                salvage_slots: [NO_SLOT; 2],
                ..Unit::default()
            };
            plain_copy.set_bit(ubits::GOLDEN, source.bit(ubits::GOLDEN));
            plain_copy.set_deity(source.deity());
            Unit::init_mut_fields(&mut plain_copy, tpl);
            self.add_to_hand(plain_copy, pools);
        }
    }

    fn on_deathrattle_triggered(&mut self, pools: CombatPools<'_>, random: &mut TrialRandom) {
        let templates = pools.templates;
        let static_effects = pools.static_effects[usize::from(self.side_index)];
        if (self.active_hooks & hooks::DEATHRATTLE_SCALING) != 0 {
            for idx in 0..self.len() {
                if !self.slots[idx].is_dead() {
                    let tpl = self.slots[idx].tpl(templates);
                    if let Some((attack, health)) = tpl.deathrattle_scaling {
                        let mult = if self.slots[idx].bit(ubits::GOLDEN) && !tpl.was_golden {
                            2
                        } else {
                            1
                        };
                        self.grant_stats(
                            idx,
                            i32::from(attack).saturating_mul(mult),
                            i32::from(health).saturating_mul(mult),
                            templates,
                        );
                    }
                    if let Some((attack, health)) = tpl.deathrattle_warband_scaling {
                        let mult = if self.slots[idx].bit(ubits::GOLDEN) && !tpl.was_golden {
                            2
                        } else {
                            1
                        };
                        let da = i32::from(attack).saturating_mul(mult);
                        let dh = i32::from(health).saturating_mul(mult);
                        for target in 0..self.len() {
                            if !self.slots[target].is_dead() {
                                self.grant_stats(target, da, dh, templates);
                            }
                        }
                    }
                }
            }
        }
        if static_effects.thornspike_pauldron_count > 0 {
            let s = u16::from(static_effects.thornspike_pauldron_count);
            self.improve_blood_gems(2 * s, s);
        }
        if static_effects.unholy_sanctum_bonus != (0, 0)
            && let Some(rightmost) = self.slots[..self.len()].iter().rposition(|u| !u.is_dead())
        {
            self.grant_stats(
                rightmost,
                i32::from(static_effects.unholy_sanctum_bonus.0),
                i32::from(static_effects.unholy_sanctum_bonus.1),
                templates,
            );
        }
        if static_effects.blood_amulet_count > 0 {
            for _ in 0..static_effects.blood_amulet_count {
                let mut candidates = [0_usize; MAX_BOARD_SIZE];
                let mut count = 0;
                for (pos, unit) in self.slots[..self.len()].iter().enumerate() {
                    if !unit.is_dead() {
                        candidates[count] = pos;
                        count += 1;
                    }
                }
                let picks = count.min(3);
                for pick in 0..picks {
                    let choice = pick + usize::from(random.choose((count - pick) as u8));
                    candidates.swap(pick, choice);
                    self.play_blood_gem(candidates[pick], 1, templates, random, 0);
                }
            }
        }
    }

    fn on_demon_dealt_damage(&mut self, source_serial: u16, templates: &[UnitTemplate]) {
        if (self.active_hooks & hooks::DEMON_DAMAGE) == 0 {
            return;
        }
        for idx in 0..self.len() {
            let buff = self.slots[idx].tpl(templates).on_demon_damage;
            if buff > 0 && self.slots[idx].serial != source_serial && !self.slots[idx].is_dead() {
                let b = i32::from(buff);
                self.grant_stats(idx, b, b, templates);
            }
        }
    }

    fn play_blood_gem(
        &mut self,
        target: usize,
        count: u32,
        templates: &[UnitTemplate],
        random: &mut TrialRandom,
        depth: u8,
    ) {
        if target >= self.len() || count == 0 {
            return;
        }
        let atk = i32::try_from(self.blood_gem.attack.saturating_mul(count)).unwrap_or(i32::MAX);
        let hp = i32::try_from(self.blood_gem.health.saturating_mul(count)).unwrap_or(i32::MAX);
        self.slots[target].blood_gem_atk = self.slots[target].blood_gem_atk.saturating_add(atk);
        self.slots[target].blood_gem_hp = self.slots[target].blood_gem_hp.saturating_add(hp);
        self.grant_stats(target, atk, hp, templates);
        let tpl = *self.slots[target].tpl(templates);
        if depth < 8
            && let Some(effect) = tpl.on_blood_gem_effect
        {
            match effect {
                OnBloodGemEffect::GainDivineShield => {
                    self.grant_bonus_keyword_depth(
                        target,
                        Keyword::DivineShield,
                        templates,
                        Some(random),
                        depth + 1,
                    );
                }
                OnBloodGemEffect::BuffOtherMinionsAttack { attack } => {
                    let count_i32 = i32::try_from(count).unwrap_or(i32::MAX);
                    let bonus = i32::from(attack).saturating_mul(count_i32);
                    for pos in 0..self.len() {
                        if pos != target && !self.slots[pos].is_dead() {
                            self.grant_stats(pos, bonus, 0, templates);
                        }
                    }
                }
                OnBloodGemEffect::PlayOnDistinctTribes { count: gem_count } => {
                    let (targets, t_len) = self.distinct_tribe_targets(Some(target), random);
                    let extra_gems = u32::from(gem_count.get()).saturating_mul(count.min(8));
                    for &pos in &targets[..t_len] {
                        self.play_blood_gem(pos, extra_gems, templates, random, depth + 1);
                    }
                }
            }
        }
        let chain = tpl.on_blood_gem;
        if chain > 0 && depth < 8 && self.len() > 1 {
            let total_chains = count.min(32);
            for _ in 0..total_chains {
                let mut choice = random.choose((self.len() - 1) as u8) as usize;
                if choice >= target {
                    choice += 1;
                }
                self.play_blood_gem(choice, u32::from(chain), templates, random, depth + 1);
            }
        }
    }

    fn check_last_minion_dies(&mut self, pools: CombatPools<'_>) -> bool {
        let static_effects = pools.static_effects[usize::from(self.side_index)];
        if self.len() != 0 {
            return false;
        }
        let mut summoned = false;
        if self.resummon_len > 0 {
            let count = usize::from(self.resummon_len).min(self.resummon_slots.len());
            self.resummon_len = 0;
            let bonus = self.undead_attack_gained_in_combat;
            for index in 0..count {
                let mut unit = self.side_pool[usize::from(self.resummon_slots[index])];
                unit.gain_undead_attack(bonus);
                if self.insert(self.len(), unit, pools).is_some() {
                    summoned = true;
                }
            }
        }
        if static_effects.sthara_sticker
            && self.len() < MAX_BOARD_SIZE
            && let Some(demon) = self.first_dead_demon()
        {
            self.set_bbit(bbits::HAS_FIRST_DEAD_DEMON, false);
            if self.insert(self.len(), demon, pools).is_some() {
                summoned = true;
            }
        }
        summoned
    }

    fn take_hand_for_summon(&mut self, index: usize) -> Unit {
        let len = usize::from(self.hand_len);
        let unit = self.hand[index];
        self.hand.copy_within(index + 1..len, index);
        self.hand_owners.copy_within(index + 1..len, index);
        self.hand_len -= 1;
        self.before_summoning_from_hand(unit)
    }

    fn before_summoning_from_hand(&self, mut unit: Unit) -> Unit {
        // The summon path reapplies the total Beast aura, including gains already in hand.
        if self.beast_aura_in_hand != (0, 0) && unit.is_tribe(Tribe::Beast) {
            unit.attack = unit.attack.saturating_sub(self.beast_aura_in_hand.0);
            unit.health = unit.health.saturating_sub(self.beast_aura_in_hand.1);
        }
        unit
    }

    fn resolve_space_summon(
        &mut self,
        summon: SpaceSummon,
        pools: CombatPools<'_>,
        random: &mut TrialRandom,
        issued: &mut u16,
    ) -> Option<bool> {
        if self.len() == MAX_BOARD_SIZE {
            return None;
        }
        match summon {
            SpaceSummon::Tentacle { stats } => {
                let taunt = Keyword::Taunt.bit();
                let mut unit = Unit {
                    attack: stats,
                    health: stats,
                    reborn_attack: stats,
                    tier_and_dr_len: 1,
                    tribes: Tribe::Beast.bit(),
                    ..Unit::default()
                };
                unit.set_flags(taunt);
                unit.set_initial_flags(taunt);
                Some(self.insert(self.len(), unit, pools).is_some())
            }
            SpaceSummon::TauntBeetle => {
                let beetle = self.make_beetle(true);
                Some(self.insert(self.len(), beetle, pools).is_some())
            }
            SpaceSummon::DiremuckMurloc => {
                let hand_len = usize::from(self.hand_len);
                let max_atk = self.hand[..hand_len]
                    .iter()
                    .filter(|unit| unit.is_tribe(Tribe::Murloc))
                    .map(|unit| unit.attack)
                    .max()?;
                let mut ties = [0_usize; MAX_HAND_SIZE];
                let mut tie_count = 0;
                for (index, unit) in self.hand[..hand_len].iter().enumerate() {
                    if unit.is_tribe(Tribe::Murloc) && unit.attack == max_atk {
                        ties[tie_count] = index;
                        tie_count += 1;
                    }
                }
                let chosen = ties[random.choose(tie_count as u8) as usize];
                let unit = self.take_hand_for_summon(chosen);
                Some(self.insert(self.len(), unit, pools).is_some())
            }
            SpaceSummon::HighestStatCopy { by_health } => {
                let best_val = self.slots[..self.len()]
                    .iter()
                    .filter(|unit| !unit.is_dead())
                    .map(|unit| if by_health { unit.health } else { unit.attack })
                    .max()?;
                let mut ties = [0_usize; MAX_BOARD_SIZE];
                let mut tie_count = 0;
                for (index, unit) in self.slots[..self.len()].iter().enumerate() {
                    let val = if by_health { unit.health } else { unit.attack };
                    if !unit.is_dead() && val == best_val {
                        ties[tie_count] = index;
                        tie_count += 1;
                    }
                }
                let chosen = ties[random.choose(tie_count as u8) as usize];
                let mut copy = self.slots[chosen];
                copy.serial = 0;
                copy.killed_by = 0;
                copy.set_bit(ubits::KILLED_BY_ATTACK, false);
                copy.set_bit(ubits::LETHAL_HIT, false);
                copy.set_bit(ubits::SHIELD_LOST, false);
                copy.set_bit(ubits::VENOMOUS_LOST, false);
                copy.took_damage_events = 0;
                copy.pending_attacks = 0;
                copy.reaction_order = 0;
                copy.set_bit(ubits::SOC_CONSUMED, true);
                Some(self.insert(chosen + 1, copy, pools).is_some())
            }
            SpaceSummon::LockAndLoadSaved { saved_idx } => {
                let idx = usize::from(saved_idx);
                if idx >= usize::from(self.saved_len) {
                    return Some(false);
                }
                let mut unit = self.side_pool[usize::from(self.saved_slots[idx])];
                unit.queue_attacks(1, issued);
                Some(self.insert(self.len(), unit, pools).is_some())
            }
            SpaceSummon::SavedExactCopy { saved_idx } => {
                let idx = usize::from(saved_idx);
                if idx >= usize::from(self.saved_len) {
                    return Some(false);
                }
                let unit = self.side_pool[usize::from(self.saved_slots[idx])];
                Some(self.insert(self.len(), unit, pools).is_some())
            }
            SpaceSummon::AncestralAutomaton { bonus } => {
                let attack = 3_i32
                    .saturating_add(bonus.0)
                    .saturating_add(self.automaton_bonus_gained_in_combat.0);
                let health = 4_i32
                    .saturating_add(bonus.1)
                    .saturating_add(self.automaton_bonus_gained_in_combat.1);
                let unit = Unit {
                    attack,
                    health,
                    reborn_attack: 3,
                    tier_and_dr_len: 2,
                    tribes: Tribe::Mech.bit(),
                    template: TPL_AUTOMATON,
                    ..Unit::default()
                };
                Some(self.insert(self.len(), unit, pools).is_some())
            }
            SpaceSummon::PrototypeAutomaton { builder_serial } => {
                let Some(builder_pos) = self.slots[..self.len()]
                    .iter()
                    .position(|unit| unit.serial == builder_serial && !unit.is_dead())
                else {
                    return Some(false);
                };
                let builder = self.slots[builder_pos];
                let unit = self.make_automaton(builder.bit(ubits::GOLDEN));
                let Some(inserted) = self.insert(builder_pos + 1, unit, pools) else {
                    return Some(false);
                };
                for keyword in crate::SEASON_15_BONUS_KEYWORDS {
                    if builder.has(keyword, pools.templates) {
                        self.grant_bonus_keyword(inserted, keyword, pools.templates, random);
                    }
                }
                Some(true)
            }
            SpaceSummon::Amalgam5050 => {
                let unit = Unit {
                    attack: 50,
                    health: 50,
                    reborn_attack: 50,
                    tier_and_dr_len: 1,
                    tribes: Tribe::All.bit(),
                    ..Unit::default()
                };
                Some(self.insert(self.len(), unit, pools).is_some())
            }
        }
    }

    fn summon_space_effects(
        &mut self,
        pools: CombatPools<'_>,
        random: &mut TrialRandom,
        issued: &mut u16,
    ) -> bool {
        if self.bbit(bbits::DEFER_SPACE_SUMMONS) {
            return false;
        }
        let mut summoned = self.summon_tentacle(pools);
        loop {
            let mut write = 0_usize;
            let len = usize::from(self.space_queue_len);
            if len == 0 {
                break;
            }
            for read in 0..len {
                let Some(item) = self.space_queue[read] else {
                    continue;
                };
                if self.len() < MAX_BOARD_SIZE
                    && let Some(did_summon) = self.resolve_space_summon(item, pools, random, issued)
                {
                    summoned |= did_summon;
                    continue;
                }
                self.space_queue[write] = Some(item);
                write += 1;
            }
            let new_len = usize::from(self.space_queue_len);
            for read in len..new_len {
                self.space_queue[write] = self.space_queue[read];
                write += 1;
            }
            for slot in &mut self.space_queue[write..new_len] {
                *slot = None;
            }
            self.space_queue_len = write as u8;
            if new_len == len || self.len() >= MAX_BOARD_SIZE {
                break;
            }
        }
        while self.boon_of_beetles > 0 && self.len() < MAX_BOARD_SIZE {
            self.boon_of_beetles -= 1;
            let beetle = self.make_beetle(true);
            if self.insert(self.len(), beetle, pools).is_some() {
                summoned = true;
            }
        }
        while self.diremuck_summons > 0 && self.len() < MAX_BOARD_SIZE {
            let hand_len = usize::from(self.hand_len);
            let max_atk = self.hand[..hand_len]
                .iter()
                .filter(|unit| unit.is_tribe(Tribe::Murloc))
                .map(|unit| unit.attack)
                .max();
            let Some(best) = max_atk else {
                break;
            };
            let mut ties = [0_usize; MAX_HAND_SIZE];
            let mut tie_count = 0;
            for (index, unit) in self.hand[..hand_len].iter().enumerate() {
                if unit.is_tribe(Tribe::Murloc) && unit.attack == best {
                    ties[tie_count] = index;
                    tie_count += 1;
                }
            }
            let chosen = ties[random.choose(tie_count as u8) as usize];
            let unit = self.take_hand_for_summon(chosen);
            self.diremuck_summons -= 1;
            if self.insert(self.len(), unit, pools).is_some() {
                summoned = true;
            }
        }
        summoned
    }

    fn resolve_damage_taken(&mut self, pools: CombatPools<'_>, random: &mut TrialRandom) {
        let templates = pools.templates;
        let static_effects = pools.static_effects[usize::from(self.side_index)];
        let tiger_bonus = static_effects.tiger_carving_bonus;
        let len = self.len();
        if (self.active_hooks & hooks::TAKE_DAMAGE) == 0 && tiger_bonus == (0, 0) {
            for unit in &mut self.slots[..len] {
                unit.took_damage_events = 0;
            }
            return;
        }
        let mut damaged = [(0_usize, 0_u8); MAX_BOARD_SIZE];
        let mut damaged_len = 0;
        for (idx, unit) in self.slots[..len].iter_mut().enumerate() {
            if unit.took_damage_events > 0 {
                damaged[damaged_len] = (idx, unit.took_damage_events);
                damaged_len += 1;
                unit.took_damage_events = 0;
            }
        }
        if damaged_len == 0 {
            return;
        }
        let mut spawned_total = 0_usize;
        for &(base_idx, events) in &damaged[..damaged_len] {
            let idx = base_idx + spawned_total;
            if !self.slots[idx].is_dead() {
                match self.slots[idx].tpl(templates).on_take_damage {
                    Some(OnTakeDamageEffect::BuffSelf { attack, health }) => {
                        let atk = i32::from(attack).saturating_mul(i32::from(events));
                        let hp = i32::from(health).saturating_mul(i32::from(events));
                        self.grant_stats(idx, atk, hp, templates);
                    }
                    Some(OnTakeDamageEffect::BuffRandomHand { attack, health }) => {
                        for _ in 0..events {
                            self.buff_random_hand(
                                i32::from(attack),
                                i32::from(health),
                                templates,
                                random,
                            );
                        }
                    }
                    Some(OnTakeDamageEffect::SummonTauntFledgling { attack, health }) => {
                        let atk = i32::from(attack).saturating_add(self.whelp_bonus.0);
                        let hp = i32::from(health).saturating_add(self.whelp_bonus.1);
                        let taunt = Keyword::Taunt.bit();
                        let mut local_spawned = 0_usize;
                        for _ in 0..events {
                            let mut token = Unit {
                                attack: atk,
                                reborn_attack: atk,
                                health: hp,
                                tier_and_dr_len: 1,
                                tribes: Tribe::Dragon.bit(),
                                template: TPL_WHELP,
                                ..Unit::default()
                            };
                            token.set_flags(taunt);
                            token.set_initial_flags(taunt);
                            if self
                                .insert((idx + 1 + local_spawned).min(self.len()), token, pools)
                                .is_some()
                            {
                                local_spawned += 1;
                                spawned_total += 1;
                            }
                        }
                    }
                    Some(OnTakeDamageEffect::ImproveUndeadAttack { attack }) => {
                        self.improve_undead_attack(
                            u32::from(attack).saturating_mul(u32::from(events)),
                        );
                    }
                    Some(OnTakeDamageEffect::ImproveBloodGems { attack, .. }) => {
                        let uses = u16::from(events).min(self.slots[idx].mut_b);
                        if uses > 0 {
                            self.slots[idx].mut_b -= uses;
                            self.improve_blood_gems(attack.saturating_mul(uses), 0);
                        }
                    }
                    Some(OnTakeDamageEffect::BuffEachTribe {
                        attack,
                        health,
                        repeats,
                    }) => {
                        let total = usize::from(events).saturating_mul(usize::from(repeats.get()));
                        for _ in 0..total {
                            self.buff_random_per_distinct_tribe(
                                i32::from(attack),
                                i32::from(health),
                                None,
                                templates,
                                random,
                            );
                        }
                    }
                    None => {}
                }
            }
            if tiger_bonus != (0, 0) {
                for _ in 0..events {
                    let mut candidates = [0_usize; MAX_BOARD_SIZE];
                    let mut count = 0;
                    for (pos, unit) in self.slots[..self.len()].iter().enumerate() {
                        if pos != idx && !unit.is_dead() {
                            candidates[count] = pos;
                            count += 1;
                        }
                    }
                    if count > 0 {
                        let chosen = candidates[usize::from(random.choose(count as u8))];
                        self.grant_stats(
                            chosen,
                            i32::from(tiger_bonus.0),
                            i32::from(tiger_bonus.1),
                            templates,
                        );
                    }
                }
            }
        }
    }

    fn resolve_venomous_loss(&mut self, pools: CombatPools<'_>) {
        let bonus = pools.static_effects[usize::from(self.side_index)].belcher_portrait_bonus;
        for idx in 0..self.len() {
            if self.slots[idx].bit(ubits::VENOMOUS_LOST) {
                self.slots[idx].set_bit(ubits::VENOMOUS_LOST, false);
                if bonus != (0, 0) && !self.slots[idx].is_dead() {
                    self.grant_stats(idx, i32::from(bonus.0), i32::from(bonus.1), pools.templates);
                }
            }
        }
    }

    fn summon_tentacle(&mut self, pools: CombatPools<'_>) -> bool {
        if self.len() == MAX_BOARD_SIZE || !self.bbit(bbits::TENTACULAR_PENDING) {
            return false;
        }
        let Some(stats) = pools.static_effects[usize::from(self.side_index)].tentacular else {
            return false;
        };
        self.set_bbit(bbits::TENTACULAR_PENDING, false);
        let stats = stats.get();
        let copies = 1 + usize::from(
            pools.static_effects[usize::from(self.side_index)].hero_power_extra_triggers,
        );
        let taunt = Keyword::Taunt.bit();
        let mut summoned = false;
        for _ in 0..copies {
            if self.len() == MAX_BOARD_SIZE {
                self.push_space_summon(SpaceSummon::Tentacle { stats });
                continue;
            }
            let mut unit = Unit {
                attack: stats,
                health: stats,
                reborn_attack: stats,
                tier_and_dr_len: 1,
                tribes: Tribe::Beast.bit(),
                ..Unit::default()
            };
            unit.set_flags(taunt);
            unit.set_initial_flags(taunt);
            if self.insert(self.len(), unit, pools).is_some() {
                summoned = true;
            }
        }
        summoned
    }

    fn summon_anomalous_twin(&mut self, pools: CombatPools<'_>) -> bool {
        if self.len() == MAX_BOARD_SIZE {
            return false;
        }
        // Resolve equal Health in favor of the leftmost candidate.
        let source = self.slots[..self.len()]
            .iter()
            .enumerate()
            .rev()
            .max_by_key(|(_, unit)| unit.health);
        if let Some((position, &unit)) = source {
            self.insert(position + 1, unit, pools);
            return true;
        }
        false
    }

    fn next_attacker(&self) -> Option<usize> {
        let len = self.len();
        let next = self.next_attacker_idx();
        (0..len)
            .map(|offset| (next + offset) % len)
            .find(|&index| self.slots[index].attack > 0)
    }

    fn grants_attack_immunity(&mut self, attacker: usize, templates: &[UnitTemplate]) -> bool {
        if self.slots[attacker].has(Keyword::ImmuneWhileAttacking, templates) {
            return true;
        }
        if self.slots[attacker].bit(ubits::RECEIVED_ECLIPSION)
            || (self.active_hooks & hooks::FRIENDLY_ATTACK) == 0
        {
            return false;
        }
        let mut granted = false;
        let len = self.len();
        for unit in self.slots[..len].iter_mut().filter(|unit| !unit.is_dead()) {
            if matches!(
                unit.tpl(templates).on_friendly_attack,
                Some(OnFriendlyAttackEffect::Eclipsion { .. })
            ) && unit.mut_b > 0
            {
                unit.mut_b -= 1;
                granted = true;
            }
        }
        self.slots[attacker].set_bit(ubits::RECEIVED_ECLIPSION, granted);
        granted
    }

    fn advance_after(&mut self, attacker: usize) {
        self.next_attacker = ((attacker + 1) % self.len()) as u8;
    }

    fn choose_target(&self, templates: &[UnitTemplate], random: &mut TrialRandom) -> Option<usize> {
        let visible = |unit: &Unit| !unit.has(Keyword::Stealth, templates);
        let taunts = self.slots[..self.len()]
            .iter()
            .any(|unit| visible(unit) && unit.has(Keyword::Taunt, templates));
        let mut candidates = [0; MAX_BOARD_SIZE];
        let mut count = 0;
        for (index, unit) in self.slots[..self.len()].iter().enumerate() {
            if visible(unit) && (!taunts || unit.has(Keyword::Taunt, templates)) {
                candidates[count] = index;
                count += 1;
            }
        }
        (count > 0).then(|| candidates[random.choose(count as u8) as usize])
    }

    fn trigger_grant_undead_nightmare(
        &mut self,
        golden: bool,
        pools: CombatPools<'_>,
        random: &mut TrialRandom,
    ) {
        if let Some(target) = self.tribe_targets(Tribe::Undead, None, 1, random).next() {
            let dr_id = find_granted_dr_id(
                pools.granted_drs,
                GrantedDeathrattleKind::SummonNightmare { golden },
            );
            if dr_id != 0 {
                let mut u = self.slots[target];
                self.push_unit_granted_dr(&mut u, dr_id);
                self.slots[target] = u;
            }
        }
    }

    fn trigger_summon_nightmare(
        &mut self,
        golden: bool,
        insert_pos: usize,
        pools: CombatPools<'_>,
    ) -> bool {
        if self.len() >= MAX_BOARD_SIZE {
            return false;
        }
        let scale = if golden { 2 } else { 1 };
        let mut token = Unit {
            attack: 8 * scale,
            health: 5 * scale,
            tribes: Tribe::Undead.bit(),
            tier_and_dr_len: 5,
            ..Unit::default()
        };
        token.set_bit(ubits::GOLDEN, golden);
        let dr_id = find_granted_dr_id(
            pools.granted_drs,
            GrantedDeathrattleKind::GrantNightmare { golden },
        );
        self.push_unit_granted_dr(&mut token, dr_id);
        self.insert(insert_pos.min(self.len()), token, pools)
            .is_some()
    }

    fn trigger_discard_two_summon_replicator(
        &mut self,
        golden: bool,
        insert_pos: usize,
        pools: CombatPools<'_>,
    ) -> bool {
        if self.hand_len < 2 {
            return false;
        }
        self.hand_len -= 2;
        self.discarded_this_game = self.discarded_this_game.saturating_add(2);
        if self.len() >= MAX_BOARD_SIZE {
            return false;
        }
        let scale = if golden { 2 } else { 1 };
        let mut token = Unit {
            attack: 12 * scale,
            health: 4 * scale,
            tribes: Tribe::Aberration.bit(),
            tier_and_dr_len: 5,
            ..Unit::default()
        };
        token.set_bit(ubits::GOLDEN, golden);
        let dr_id = find_granted_dr_id(
            pools.granted_drs,
            GrantedDeathrattleKind::Replicator { golden },
        );
        self.push_unit_granted_dr(&mut token, dr_id);
        self.insert(insert_pos.min(self.len()), token, pools)
            .is_some()
    }

    fn trigger_leapfrogger(
        &mut self,
        attack: u16,
        health: u16,
        pools: CombatPools<'_>,
        random: &mut TrialRandom,
    ) {
        if let Some(target) = self.tribe_targets(Tribe::Beast, None, 1, random).next() {
            self.grant_stats(
                target,
                i32::from(attack),
                i32::from(health),
                pools.templates,
            );
            if attack >= 2 {
                self.slots[target].leapfrogger_golden =
                    self.slots[target].leapfrogger_golden.saturating_add(1);
            } else {
                self.slots[target].leapfrogger_normal =
                    self.slots[target].leapfrogger_normal.saturating_add(1);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn trigger_unit_deathrattles(
        &mut self,
        unit: Unit,
        insert_pos: usize,
        opposing: &mut Self,
        opposing_wave: &DeathWave,
        pools: CombatPools<'_>,
        repeats: u16,
        random: &mut TrialRandom,
        issued: &mut u16,
    ) -> (usize, bool) {
        let templates = pools.templates;
        let static_effects = pools.static_effects[usize::from(self.side_index)];
        let mut spawned = 0;
        let mut killed_opponent = false;
        let consume_phylactery = |board: &mut Board| -> u16 {
            if board.deathly_phylactery_charges > 0 {
                board.deathly_phylactery_charges -= 1;
                1
            } else {
                0
            }
        };
        let has_dr_trinkets = static_effects.unholy_sanctum_bonus != (0, 0)
            || static_effects.blood_amulet_count > 0
            || static_effects.thornspike_pauldron_count > 0;
        for dr_idx in 0..usize::from(unit.dr_len()) {
            let Some(slot) = self.unit_dr_at(&unit, dr_idx) else {
                continue;
            };
            let spawn = pools.spawns[slot.get() - 1];
            let dr_repeats = repeats.saturating_add(consume_phylactery(self));
            for _ in 0..dr_repeats {
                let mut did_effect = false;
                for _ in 0..spawn.count {
                    let mut token = Unit {
                        tribes: spawn.tribes,
                        attack: spawn.attack,
                        reborn_attack: spawn.attack,
                        health: spawn.health,
                        tier_and_dr_len: (u8::from(spawn.summoned_deathrattle.is_some()) << 3)
                            | spawn.tier,
                        drs: [
                            spawn
                                .summoned_deathrattle
                                .map(|s| s.get() as u16)
                                .unwrap_or(0),
                            0,
                        ],
                        ..Unit::default()
                    };
                    token.set_flags(spawn.flags);
                    token.set_initial_flags(spawn.flags);
                    token.set_shield_hits(u8::from(spawn.flags & Keyword::DivineShield.bit() != 0));
                    if let Some(knight) = spawn.summoned_knight {
                        token = self.make_knight(knight, templates);
                    } else if token.is_tribe(Tribe::Undead) {
                        token.attack = add_attack(token.attack, self.undead_attack_bonus);
                        token.reborn_attack = token.attack;
                    }
                    if spawn.attack_immediately {
                        token.queue_attacks(1, issued);
                    }
                    if self
                        .insert((insert_pos + spawned).min(self.len()), token, pools)
                        .is_some()
                    {
                        spawned += 1;
                        did_effect = true;
                    }
                }
                if spawn.friendly_attack_buff > 0 {
                    for idx in 0..self.len() {
                        self.grant_stats(idx, spawn.friendly_attack_buff, 0, templates);
                    }
                    did_effect = true;
                }
                if let Some(effect) = spawn.friendly_effect {
                    let added = self.friendly_deathrattle(
                        effect,
                        unit,
                        (insert_pos + spawned).min(self.len()),
                        opposing,
                        opposing_wave,
                        pools,
                        random,
                        issued,
                    );
                    spawned += added;
                    did_effect = true;
                }
                let olen = opposing.len();
                if spawn.destroy_killer
                    && unit.killed_by != 0
                    && let Some(killer) = opposing.slots[..olen]
                        .iter_mut()
                        .find(|killer| killer.serial == unit.killed_by && !killer.is_dead())
                {
                    killer.damage = killer.damage.saturating_add(killer.health);
                    killer.health = 0;
                    killer.set_bit(ubits::LETHAL_HIT, true);
                    killer.killed_by = unit.serial;
                    killed_opponent = true;
                    did_effect = true;
                }
                self.on_deathrattle_triggered(pools, random);
                if !did_effect
                    && !has_dr_trinkets
                    && self.len() == MAX_BOARD_SIZE
                    && spawn.friendly_attack_buff == 0
                    && spawn.friendly_effect.is_none()
                    && !spawn.destroy_killer
                    && (self.active_hooks & (hooks::DEATHRATTLE_SCALING | hooks::EXCESS_SUMMON))
                        == 0
                {
                    break;
                }
            }
        }
        for gd_idx in 0..usize::from(unit.granted_dr_len()) {
            let dr_id = self.unit_granted_dr_at(&unit, gd_idx);
            if dr_id == 0 {
                continue;
            }
            let kind = pools.granted_drs[usize::from(dr_id - 1)];
            let dr_repeats = repeats.saturating_add(consume_phylactery(self));
            for _ in 0..dr_repeats {
                match kind {
                    GrantedDeathrattleKind::NoOp => {}
                    GrantedDeathrattleKind::FlourishingFrostling => {
                        let token = self.make_flourishing_frostling();
                        if self
                            .insert((insert_pos + spawned).min(self.len()), token, pools)
                            .is_some()
                        {
                            spawned += 1;
                        }
                    }
                    GrantedDeathrattleKind::SkyPirateFromOwnAttack => {
                        let atk = 1_i32.saturating_add(unit.attack.max(0));
                        let mut token = Unit {
                            attack: atk,
                            reborn_attack: atk,
                            health: 1,
                            tier_and_dr_len: 1,
                            tribes: Tribe::Pirate.bit(),
                            template: TPL_SKY_PIRATE,
                            ..Unit::default()
                        };
                        token.queue_attacks(1, issued);
                        if self
                            .insert((insert_pos + spawned).min(self.len()), token, pools)
                            .is_some()
                        {
                            spawned += 1;
                        }
                    }
                    GrantedDeathrattleKind::BuffWarbandPermanent { attack, health } => {
                        for idx in 0..self.len() {
                            if !self.slots[idx].is_dead() {
                                self.grant_stats(
                                    idx,
                                    i32::from(attack),
                                    i32::from(health),
                                    templates,
                                );
                            }
                        }
                    }
                    GrantedDeathrattleKind::SummonAutomaton { golden } => {
                        let token = self.make_automaton(golden);
                        if self
                            .insert((insert_pos + spawned).min(self.len()), token, pools)
                            .is_some()
                        {
                            spawned += 1;
                        }
                    }
                    GrantedDeathrattleKind::SummonScallywag { golden } => {
                        let token = Self::make_scallywag(golden, pools.granted_drs);
                        if self
                            .insert((insert_pos + spawned).min(self.len()), token, pools)
                            .is_some()
                        {
                            spawned += 1;
                        }
                    }
                    GrantedDeathrattleKind::SkyPirate { golden } => {
                        let (atk, hp) = if golden { (2, 2) } else { (1, 1) };
                        let mut token = Unit {
                            attack: atk,
                            reborn_attack: atk,
                            health: hp,
                            tier_and_dr_len: 1,
                            tribes: Tribe::Pirate.bit(),
                            template: TPL_SKY_PIRATE,
                            ..Unit::default()
                        };
                        token.set_bit(ubits::GOLDEN, golden);
                        token.queue_attacks(1, issued);
                        if self
                            .insert((insert_pos + spawned).min(self.len()), token, pools)
                            .is_some()
                        {
                            spawned += 1;
                        }
                    }
                    GrantedDeathrattleKind::Leapfrogger { attack, health } => {
                        self.trigger_leapfrogger(attack, health, pools, random);
                    }
                    GrantedDeathrattleKind::SummonNightmare { golden } => {
                        if self.trigger_summon_nightmare(golden, insert_pos + spawned, pools) {
                            spawned += 1;
                        }
                    }
                    GrantedDeathrattleKind::GrantNightmare { golden } => {
                        self.trigger_grant_undead_nightmare(golden, pools, random);
                    }
                    GrantedDeathrattleKind::Replicator { golden } => {
                        if self.trigger_discard_two_summon_replicator(
                            golden,
                            insert_pos + spawned,
                            pools,
                        ) {
                            spawned += 1;
                        }
                    }
                }
                self.on_deathrattle_triggered(pools, random);
            }
        }
        for (stacks, (attack, health)) in [
            (unit.leapfrogger_normal, (1_u16, 1_u16)),
            (unit.leapfrogger_golden, (2_u16, 2_u16)),
        ] {
            for _ in 0..stacks {
                let dr_repeats = repeats.saturating_add(consume_phylactery(self));
                for _ in 0..dr_repeats {
                    self.trigger_leapfrogger(attack, health, pools, random);
                    self.on_deathrattle_triggered(pools, random);
                }
            }
        }
        if let Some((DeityKind::YShaarj, golden)) = unit.deity() {
            let count = usize::from(self.dead_aberration_count).min(if golden { 4 } else { 2 });
            let dr_repeats = repeats.saturating_add(consume_phylactery(self));
            for _ in 0..dr_repeats {
                for index in 0..count {
                    if self.len() == MAX_BOARD_SIZE {
                        break;
                    }
                    let copy = self.side_pool[usize::from(self.dead_aberration_slots[index])];
                    if self
                        .insert((insert_pos + spawned).min(self.len()), copy, pools)
                        .is_some()
                    {
                        spawned += 1;
                    }
                }
                self.on_deathrattle_triggered(pools, random);
            }
        }
        if matches!(unit.deity(), Some((DeityKind::NZoth, _))) {
            let dr_repeats = repeats.saturating_add(consume_phylactery(self));
            for _ in 0..dr_repeats {
                self.set_bbit(bbits::DEITY_AWAKENED, false);
                self.deity_remaining = 3;
                self.on_deathrattle_triggered(pools, random);
            }
        }
        if unit.bit(ubits::FRAGRANT_PHYLACTERY) {
            let hp_copies = 1 + usize::from(static_effects.hero_power_extra_triggers);
            let base_attack = unit.attack.max(0);
            let base_health = unit.health.saturating_add(unit.damage).max(0);
            for _ in 0..hp_copies {
                let dr_repeats = repeats.saturating_add(consume_phylactery(self));
                for _ in 0..dr_repeats {
                    for idx in 0..self.len() {
                        if !self.slots[idx].is_dead() {
                            self.grant_stats(idx, base_attack, base_health, templates);
                        }
                    }
                    self.on_deathrattle_triggered(pools, random);
                }
            }
        }
        (spawned, killed_opponent)
    }

    fn clean_revivable_copy(mut unit: Unit) -> Unit {
        let flags = unit.initial_flags();
        unit.health = unit.health.saturating_add(unit.damage).max(1);
        unit.damage = 0;
        unit.set_bit(ubits::LETHAL_HIT, false);
        unit.set_bit(ubits::SHIELD_LOST, false);
        unit.set_bit(ubits::VENOMOUS_LOST, false);
        unit.took_damage_events = 0;
        unit.set_bit(ubits::KILLED_BY_ATTACK, false);
        unit.set_flags(flags);
        unit.set_initial_flags(flags);
        unit.set_shield_hits(if flags & Keyword::TorethShield.bit() != 0 {
            3
        } else {
            u8::from(flags & Keyword::DivineShield.bit() != 0)
        });
        unit.killed_by = 0;
        unit.deaths_since_avenge = 0;
        unit.pending_attacks = 0;
        unit.reaction_order = 0;
        unit.set_bit(ubits::SOC_CONSUMED, true);
        unit.salvage_slots = [NO_SLOT; 2];
        unit.set_salvage_len(0);
        unit.granted_drs = [0; 2];
        unit.set_granted_dr_len(0);
        unit.dr_overflow_slot |= 0xF0;
        unit.leapfrogger_normal = 0;
        unit.leapfrogger_golden = 0;
        unit
    }

    fn plain_copy_of(source: Unit, templates: &[UnitTemplate]) -> Unit {
        if source.template == 0 {
            return Self::clean_revivable_copy(source);
        }
        let tpl = source.tpl(templates);
        let base_flags = tpl.base_flags;
        let base_dr = tpl.base_dr;
        let mut copy = Unit {
            attack: tpl.base_attack,
            reborn_attack: tpl.base_attack,
            health: tpl.base_health.max(1),
            drs: [base_dr, 0],
            template: source.template,
            tribes: source.tribes,
            tier_and_dr_len: (u8::from(base_dr != 0) << 3) | source.tier(),
            dr_overflow_slot: 0xFF,
            salvage_slots: [NO_SLOT; 2],
            ..Unit::default()
        };
        copy.set_flags(base_flags);
        copy.set_initial_flags(base_flags);
        copy.set_shield_hits(u8::from(base_flags & Keyword::DivineShield.bit() != 0));
        copy.set_bit(ubits::GOLDEN, source.bit(ubits::GOLDEN));
        copy.set_bit(ubits::SOC_CONSUMED, true);
        copy.set_deity(source.deity());
        Unit::init_mut_fields(&mut copy, tpl);
        copy
    }

    fn is_warghoul(&self, unit: &Unit, spawns: &[Spawn]) -> bool {
        (0..usize::from(unit.dr_len())).any(|i| {
            self.unit_dr_at(unit, i).is_some_and(|slot| {
                matches!(
                    spawns[slot.get() - 1].friendly_effect,
                    Some(FriendlyDeathrattle::TriggerAdjacentDeathrattles { .. })
                )
            })
        })
    }

    fn share_stats_targets(
        &mut self,
        attack: i32,
        health: i32,
        targets: usize,
        templates: &[UnitTemplate],
        random: &mut TrialRandom,
    ) {
        if (attack == 0 && health == 0) || targets == 0 {
            return;
        }
        let mut candidates = [0_usize; MAX_BOARD_SIZE];
        let mut count = 0;
        for (idx, unit) in self.slots[..self.len()].iter().enumerate() {
            if !unit.is_dead() {
                candidates[count] = idx;
                count += 1;
            }
        }
        let picks = count.min(targets);
        for pick in 0..picks {
            let choice = pick + usize::from(random.choose((count - pick) as u8));
            candidates.swap(pick, choice);
            self.grant_stats(candidates[pick], attack, health, templates);
        }
    }

    fn remove_dead(&mut self, templates: &[UnitTemplate]) -> DeathWave {
        if !self.has_dead() {
            return DeathWave::default();
        }
        let mut wave = DeathWave {
            knight_deaths_before: self.knight_deaths,
            sanlayn_deaths_before: self.sanlayn_scribe_deaths,
            undead_bonus_before: self.undead_attack_bonus,
            deity_ready_before_wave: self.deity_packed != 0
                && self.deity_remaining == 0
                && !self.bbit(bbits::DEITY_AWAKENED),
            ..DeathWave::default()
        };
        let mut alive = 0;
        let mut removed_before_cursor = 0;
        let len = self.len();
        let next = self.next_attacker_idx();
        for index in 0..len {
            let unit = self.slots[index];
            if unit.is_dead() {
                wave.units[wave.len] = (alive, unit);
                wave.len += 1;
                if index < next {
                    removed_before_cursor += 1;
                }
            } else {
                self.slots[alive] = unit;
                alive += 1;
            }
        }
        self.len = alive as u8;
        self.next_attacker = (next - removed_before_cursor) as u8;
        self.recompute_hooks(templates);
        wave
    }

    fn record_deaths(
        &mut self,
        opposing: &mut Self,
        wave: &DeathWave,
        opposing_wave: &DeathWave,
        pools: CombatPools<'_>,
        random: &mut TrialRandom,
    ) {
        let templates = pools.templates;
        let static_effects = pools.static_effects[usize::from(self.side_index)];
        let opp_static = pools.static_effects[usize::from(opposing.side_index)];
        if wave.len > 0 && self.active_hooks & hooks::COMBAT_MISSION != 0 {
            for idx in 0..self.len() {
                self.advance_mission(
                    idx,
                    crate::CombatMissionEvent::FriendlyDeath,
                    wave.len as u16,
                    pools,
                    false,
                );
            }
        }
        for &(position, unit) in &wave.units[..wave.len] {
            self.friendly_deaths_this_combat = self.friendly_deaths_this_combat.saturating_add(1);
            if let Some((tribe, atk)) = unit.tpl(templates).other_tribe_attack_aura {
                let tpl = unit.tpl(templates);
                let mult = if unit.bit(ubits::GOLDEN) && !tpl.was_golden {
                    2
                } else {
                    1
                };
                let delta = i32::from(atk).saturating_mul(mult);
                for idx in 0..self.len() {
                    if !self.slots[idx].is_dead() && self.slots[idx].is_tribe(tribe) {
                        self.slots[idx].attack =
                            self.slots[idx].attack.saturating_sub(delta).max(0);
                    }
                }
            }
            let ritual_dagger_bonus = if static_effects.ritual_dagger && unit.has_any_deathrattle()
            {
                5
            } else {
                0
            };
            if unit.is_tribe(Tribe::Aberration) {
                self.aberration_died(position, unit);
            }
            if unit.is_tribe(Tribe::Mech) {
                self.mechs_died_this_combat = self.mechs_died_this_combat.saturating_add(1);
                if self.dead_mech_count == 0
                    && static_effects.boom_controller
                    && !self.bbit(bbits::BOOM_CONTROLLER_FIRED)
                {
                    let mut clean = Self::clean_revivable_copy(unit);
                    if ritual_dagger_bonus > 0 {
                        clean.add_stats(ritual_dagger_bonus, ritual_dagger_bonus);
                    }
                    self.set_bbit(bbits::BOOM_CONTROLLER_FIRED, true);
                    if let Some(saved_idx) = self.save_unit(clean) {
                        self.push_space_summon(SpaceSummon::SavedExactCopy { saved_idx });
                    }
                }
                let idx = usize::from(self.dead_mech_count);
                if idx < self.dead_mech_slots.len() {
                    let plain = Self::plain_copy_of(unit, templates);
                    if let Some(pool_idx) = self.alloc_side_unit(plain) {
                        self.dead_mech_slots[idx] = pool_idx;
                        self.dead_mech_count += 1;
                    }
                }
            }
            if unit.is_tribe(Tribe::Demon) && !self.bbit(bbits::HAS_FIRST_DEAD_DEMON) {
                let mut clean = Self::clean_revivable_copy(unit);
                if ritual_dagger_bonus > 0 {
                    clean.add_stats(ritual_dagger_bonus, ritual_dagger_bonus);
                }
                if let Some(pool_idx) = self.alloc_side_unit(clean) {
                    self.first_dead_demon_slot = pool_idx;
                    self.set_bbit(bbits::HAS_FIRST_DEAD_DEMON, true);
                }
            }
            if static_effects.first_death_share_stats > 0 && !self.bbit(bbits::FIRST_DEATH_SHARED) {
                self.set_bbit(bbits::FIRST_DEATH_SHARED, true);
                let atk = unit.attack.max(0);
                let hp = unit.health.saturating_add(unit.damage).max(0);
                self.share_stats_targets(
                    atk,
                    hp,
                    usize::from(static_effects.first_death_share_stats),
                    templates,
                    random,
                );
            }
            if static_effects.scrapsmith_portrait
                && unit.has(Keyword::Taunt, templates)
                && (self.active_hooks & hooks::SCRAPSMITH) != 0
            {
                for idx in 0..self.len() {
                    if !self.slots[idx].is_dead() && self.slots[idx].tpl(templates).is_scrapsmith {
                        self.play_blood_gem(idx, 1, templates, random, 0);
                    }
                }
            }
            if static_effects.eternal_portrait_undead_buff != (0, 0) && unit.is_tribe(Tribe::Undead)
            {
                let (a, h) = static_effects.eternal_portrait_undead_buff;
                self.eternal_knight_bonus.0 =
                    self.eternal_knight_bonus.0.saturating_add(i32::from(a));
                self.eternal_knight_bonus.1 =
                    self.eternal_knight_bonus.1.saturating_add(i32::from(h));
                if (self.active_hooks & hooks::ETERNAL_KNIGHT) != 0 {
                    for idx in 0..self.len() {
                        if !self.slots[idx].is_dead()
                            && self.slots[idx].tpl(templates).eternal_knight.is_some()
                        {
                            self.grant_stats(idx, i32::from(a), i32::from(h), templates);
                        }
                    }
                }
            }
            if self.snarky_portrait_bonus > 0 && unit.tpl(templates).is_fishbait {
                let bonus = i32::from(self.snarky_portrait_bonus);
                for idx in 0..self.len() {
                    if !self.slots[idx].is_dead() && self.slots[idx].is_tribe(Tribe::Beast) {
                        self.grant_stats(idx, bonus, bonus, templates);
                    }
                }
                self.snarky_portrait_bonus = self.snarky_portrait_bonus.saturating_add(4);
            }
            if static_effects.eye_of_dalaran && unit.tribes == 0 {
                self.trigger_non_minion_hand_add(templates);
            }
            if unit.killed_by != 0 {
                let living_killer = opposing.slots[..opposing.len()]
                    .iter()
                    .position(|killer| killer.serial == unit.killed_by && !killer.is_dead());
                let dead_killer = opposing_wave.units[..opposing_wave.len]
                    .iter()
                    .find(|(_, killer)| killer.serial == unit.killed_by)
                    .map(|(_, killer)| *killer);
                let dead_atk = unit.attack.max(0);
                let dead_max_hp = unit.health.saturating_add(unit.damage).max(0);
                if let Some(k_idx) = living_killer
                    && opp_static.attack_per_kill > 0
                {
                    let atk = opp_static
                        .attack_per_kill
                        .saturating_mul(1 + u16::from(opp_static.hero_power_extra_triggers));
                    opposing.grant_stats(k_idx, i32::from(atk), 0, templates);
                }
                let killer_effect = living_killer
                    .and_then(|k_idx| opposing.slots[k_idx].tpl(templates).on_self_kill)
                    .or_else(|| dead_killer.and_then(|k| k.tpl(templates).on_self_kill));
                if let Some(effect) = killer_effect {
                    match effect {
                        OnSelfKillEffect::BuffRandomHand { attack, health } => {
                            opposing.buff_random_hand(
                                i32::from(attack),
                                i32::from(health),
                                templates,
                                random,
                            );
                        }
                        OnSelfKillEffect::BuffRandomHandWithDeadMaxStats {
                            multiplier,
                            on_attack_only,
                        } if !on_attack_only || unit.bit(ubits::KILLED_BY_ATTACK) => {
                            let mult = i32::from(multiplier.get());
                            opposing.buff_random_hand(
                                dead_atk.saturating_mul(mult),
                                dead_max_hp.saturating_mul(mult),
                                templates,
                                random,
                            );
                        }
                        OnSelfKillEffect::BuffRandomHandWithDeadMaxStats { .. } => {}
                    }
                }
                if (living_killer.is_some() || dead_killer.is_some())
                    && (opposing.active_hooks & hooks::FRIENDLY_KILL) != 0
                {
                    for o_idx in 0..opposing.len() {
                        if !opposing.slots[o_idx].is_dead()
                            && let Some(OnFriendlyKillEffect::BuffSelfHealth { health }) =
                                opposing.slots[o_idx].tpl(templates).on_friendly_kill
                        {
                            opposing.grant_stats(o_idx, 0, i32::from(health), templates);
                        }
                    }
                }
            }
            if (self.active_hooks & hooks::FRIENDLY_DEATH) != 0 {
                let dead_atk = unit.attack.max(0);
                let dead_max_hp = unit.health.saturating_add(unit.damage).max(0);
                for idx in 0..self.len() {
                    if self.slots[idx].is_dead() {
                        continue;
                    }
                    match self.slots[idx].tpl(templates).on_friendly_death {
                        Some(OnFriendlyDeathEffect::RotHideGnoll { attack }) => {
                            self.grant_stats(idx, i32::from(attack), 0, templates);
                        }
                        Some(OnFriendlyDeathEffect::Monstrosity { multiplier }) => {
                            let atk = dead_atk.saturating_mul(i32::from(multiplier.get()));
                            self.grant_stats(idx, atk, 0, templates);
                        }
                        Some(OnFriendlyDeathEffect::ShadowyConstruct { .. })
                            if self.slots[idx].mut_b > 0 =>
                        {
                            self.slots[idx].mut_b -= 1;
                            self.grant_stats(idx, dead_atk, dead_max_hp, templates);
                        }
                        Some(OnFriendlyDeathEffect::ImproveUndeadAttackOnDeathrattle {
                            attack,
                        }) if unit.has_any_deathrattle() => {
                            self.improve_undead_attack(u32::from(attack));
                        }
                        Some(OnFriendlyDeathEffect::BuffSelfOnTribeDeath {
                            tribe,
                            attack,
                            health,
                        }) if unit.is_tribe(tribe) => {
                            self.grant_stats(idx, i32::from(attack), i32::from(health), templates);
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    fn resolve_deathrattles_and_avenge(
        &mut self,
        opposing: &mut Self,
        wave: &mut DeathWave,
        opposing_wave: &DeathWave,
        pools: CombatPools<'_>,
        random: &mut TrialRandom,
        issued: &mut u16,
    ) {
        let templates = pools.templates;
        let static_effects = pools.static_effects[usize::from(self.side_index)];
        let repeats = self.deathrattle_repeats(static_effects, templates);
        let has_avenge = (self.active_hooks & hooks::AVENGE) != 0
            || static_effects.tumbling_disaster_avenge_stacks > 0
            || static_effects.side_avenge_len > 0;
        if wave.len > 0 && wave.deity_ready_before_wave {
            // A Deity that found no space in an earlier wave awakens before these Deathrattles.
            self.awaken_deity(pools, random);
        }
        let last_survivor_serial = self.serial;
        // Resolve this side's Deathrattles left to right, then count each death for Avenge.
        let mut spawned = 0;
        for (dead, &(position, unit)) in wave.units[..wave.len].iter().enumerate() {
            if unit.tpl(templates).eternal_knight.is_some() {
                self.knight_deaths += 1;
                if (self.active_hooks & hooks::ETERNAL_KNIGHT) != 0 {
                    let len = self.len();
                    for slot in &mut self.slots[..len] {
                        if slot.tpl(templates).eternal_knight.is_some() {
                            slot.knight_died(1, templates);
                        }
                    }
                }
            }
            if unit.tpl(templates).sanlayn_scribe.is_some() {
                self.sanlayn_scribe_deaths += 1;
                if (self.active_hooks & hooks::SANLAYN) != 0 {
                    let len = self.len();
                    for slot in &mut self.slots[..len] {
                        if slot.tpl(templates).sanlayn_scribe.is_some() {
                            slot.sanlayn_scribe_died(1, templates);
                        }
                    }
                }
            }
            if static_effects.blood_golem_sticker
                && unit.is_tribe(Tribe::Quilboar)
                && (unit.blood_gem_atk > 0 || unit.blood_gem_hp > 0)
            {
                let atk = unit.blood_gem_atk.max(0);
                let hp = unit.blood_gem_hp.max(1);
                let golem = Unit {
                    attack: atk,
                    reborn_attack: atk,
                    health: hp,
                    tier_and_dr_len: 1,
                    tribes: Tribe::Quilboar.bit(),
                    ..Unit::default()
                };
                if self
                    .insert((position + spawned).min(self.len()), golem, pools)
                    .is_some()
                {
                    spawned += 1;
                }
            }
            if unit.has_any_deathrattle() {
                let (added, _) = self.trigger_unit_deathrattles(
                    unit,
                    position + spawned,
                    opposing,
                    opposing_wave,
                    pools,
                    repeats,
                    random,
                    issued,
                );
                spawned += added;
                if (self.active_hooks & hooks::FISH_COPIES) != 0 {
                    let mut dr_ids = [0_u16; MAX_UNIT_DEATHRATTLES];
                    let dr_cnt = usize::from(unit.dr_len()).min(MAX_UNIT_DEATHRATTLES);
                    for (i, slot) in dr_ids.iter_mut().enumerate().take(dr_cnt) {
                        *slot = self.unit_dr_at(&unit, i).map_or(0, |n| n.get() as u16);
                    }
                    let mut gd_ids = [0_u8; 6];
                    let gd_cnt = usize::from(unit.granted_dr_len()).min(6);
                    for (i, slot) in gd_ids.iter_mut().enumerate().take(gd_cnt) {
                        *slot = self.unit_granted_dr_at(&unit, i);
                    }
                    for ally_idx in 0..self.len() {
                        let copies = self.slots[ally_idx].tpl(templates).fish_copies;
                        if copies > 0
                            && self.slots[ally_idx].serial != unit.serial
                            && !self.slots[ally_idx].is_dead()
                        {
                            let mut ally = self.slots[ally_idx];
                            for _ in 0..copies {
                                for &dr_id in &dr_ids[..dr_cnt] {
                                    if dr_id != 0 {
                                        self.push_unit_dr(&mut ally, dr_id);
                                    }
                                }
                                for &gd_id in &gd_ids[..gd_cnt] {
                                    if gd_id != 0 {
                                        self.push_unit_granted_dr(&mut ally, gd_id);
                                    }
                                }
                                ally.leapfrogger_normal = ally
                                    .leapfrogger_normal
                                    .saturating_add(unit.leapfrogger_normal);
                                ally.leapfrogger_golden = ally
                                    .leapfrogger_golden
                                    .saturating_add(unit.leapfrogger_golden);
                                for &s_slot in
                                    &unit.salvage_slots[..usize::from(unit.salvage_len())]
                                {
                                    let len = usize::from(ally.salvage_len());
                                    if len < ally.salvage_slots.len() {
                                        ally.salvage_slots[len] = s_slot;
                                        ally.set_salvage_len((len + 1) as u8);
                                    }
                                }
                                if unit.bit(ubits::FRAGRANT_PHYLACTERY) {
                                    ally.set_bit(ubits::FRAGRANT_PHYLACTERY, true);
                                }
                                if ally.deity().is_none()
                                    && matches!(unit.deity(), Some((DeityKind::YShaarj, _)))
                                {
                                    ally.set_deity(unit.deity());
                                }
                            }
                            self.slots[ally_idx] = ally;
                        }
                    }
                }
            }
            wave.tokens_through[dead] = spawned;
        }
        // Season 15 (Patch 37.2.1): awaken a ready Deity after Deathrattles and before Avenge so
        // Merciless Warden deals its C'Thun-buffed Attack when both trigger on the same death wave.
        if pools.static_effects[usize::from(self.side_index)].season_15 {
            self.awaken_deity(pools, random);
        }
        if has_avenge {
            for _ in 0..wave.len {
                self.trigger_avenge(last_survivor_serial, opposing, pools, random, issued);
            }
        }
        self.trigger_death_secrets(wave, pools, random);
    }

    fn trigger_reckoning(&mut self, enemy: &mut Self, target: usize) {
        if self.secrets_len == 0 || target >= enemy.len() || enemy.slots[target].is_dead() {
            return;
        }
        let len = usize::from(self.secrets_len);
        if let Some(idx) = self.secrets[..len]
            .iter()
            .position(|&s| s == Some(CombatSecret::Reckoning))
        {
            let unit = &mut enemy.slots[target];
            unit.damage = unit.damage.saturating_add(unit.health);
            unit.health = 0;
            unit.set_bit(ubits::LETHAL_HIT, true);
            self.secrets.copy_within(idx + 1..len, idx);
            self.secrets[len - 1] = None;
            self.secrets_len -= 1;
        }
    }

    fn trigger_death_secrets(
        &mut self,
        wave: &DeathWave,
        pools: CombatPools<'_>,
        random: &mut TrialRandom,
    ) {
        if self.secrets_len == 0 || wave.len == 0 {
            return;
        }
        let (position, dead_unit) = wave.units[0];
        let mut idx = 0_usize;
        while idx < usize::from(self.secrets_len) {
            let Some(secret) = self.secrets[idx] else {
                idx += 1;
                continue;
            };
            let triggered = match secret {
                CombatSecret::Effigy if self.len() < MAX_BOARD_SIZE => {
                    let chosen =
                        pick_pool_unit(pools.shop, |u| u.tier() == dead_unit.tier(), random)
                            .or_else(|| pick_pool_unit(pools.shop, |_| true, random));
                    if let Some(u) = chosen {
                        let unit = self.prepare_pool_unit(u, pools.templates);
                        self.insert(
                            (position + wave.tokens_through[0]).min(self.len()),
                            unit,
                            pools,
                        )
                        .is_some()
                    } else {
                        false
                    }
                }
                CombatSecret::Avenge => {
                    let mut candidates = [0_usize; MAX_BOARD_SIZE];
                    let mut count = 0;
                    for (pos, unit) in self.slots[..self.len()].iter().enumerate() {
                        if !unit.is_dead() {
                            candidates[count] = pos;
                            count += 1;
                        }
                    }
                    if count > 0 {
                        let chosen = candidates[usize::from(random.choose(count as u8))];
                        self.grant_stats(chosen, 3, 2, pools.templates);
                        true
                    } else {
                        false
                    }
                }
                CombatSecret::Redemption { full_health } if self.len() < MAX_BOARD_SIZE => {
                    let templates = pools.templates;
                    let mut revived = Self::clean_revivable_copy(dead_unit);
                    if !full_health {
                        revived.gain_undead_attack(
                            self.undead_attack_bonus - wave.undead_bonus_before,
                        );
                        revived
                            .knight_died(self.knight_deaths - wave.knight_deaths_before, templates);
                        revived.sanlayn_scribe_died(
                            self.sanlayn_scribe_deaths - wave.sanlayn_deaths_before,
                            templates,
                        );
                        let tpl = revived.tpl(templates);
                        let (attack, health) = if let Some(mut knight) = tpl.eternal_knight {
                            knight.previous_deaths =
                                u32::try_from(revived.mut_a.max(0)).unwrap_or(0);
                            knight.undead_attack_bonus = knight
                                .undead_attack_bonus
                                .saturating_add(self.undead_attack_gained_in_combat);
                            let (base_attack, _) = knight.stats_per_death();
                            let (bonus_attack, bonus_health) = knight.bonus();
                            (
                                base_attack
                                    .saturating_add(bonus_attack)
                                    .saturating_add(self.eternal_knight_bonus.0),
                                1_i32
                                    .saturating_add(bonus_health)
                                    .saturating_add(self.eternal_knight_bonus.1),
                            )
                        } else if let Some(mut scribe) = tpl.sanlayn_scribe {
                            scribe.previous_deaths =
                                u32::try_from(revived.mut_a.max(0)).unwrap_or(0);
                            let (base_attack, _) = scribe.stats_per_death();
                            let (bonus_attack, bonus_health) = scribe.bonus();
                            (
                                base_attack.saturating_add(bonus_attack),
                                1_i32.saturating_add(bonus_health),
                            )
                        } else if tpl.is_whelp {
                            (revived.reborn_attack.saturating_add(self.whelp_bonus.0), 1)
                        } else {
                            (revived.reborn_attack, 1)
                        };
                        revived.attack = attack;
                        revived.health = health;
                        let updated_mut_a = revived.mut_a;
                        Unit::init_mut_fields(&mut revived, tpl);
                        if tpl.eternal_knight.is_some() || tpl.sanlayn_scribe.is_some() {
                            revived.mut_a = updated_mut_a;
                        }
                    }
                    self.insert(
                        (position + wave.tokens_through[0]).min(self.len()),
                        revived,
                        pools,
                    )
                    .is_some()
                }
                CombatSecret::HandOfSalvation if self.len() < MAX_BOARD_SIZE => {
                    let deaths_before = self
                        .friendly_deaths_this_combat
                        .saturating_sub(wave.len as u16);
                    if deaths_before < 2 && self.friendly_deaths_this_combat >= 2 {
                        let target_wave_idx = usize::from(2 - deaths_before - 1);
                        let (target_pos, target_unit) = wave.units[target_wave_idx];
                        let revived = Self::clean_revivable_copy(target_unit);
                        self.insert(
                            (target_pos + wave.tokens_through[target_wave_idx]).min(self.len()),
                            revived,
                            pools,
                        )
                        .is_some()
                    } else {
                        false
                    }
                }
                _ => false,
            };
            if triggered {
                let len = usize::from(self.secrets_len);
                self.secrets.copy_within(idx + 1..len, idx);
                self.secrets[len - 1] = None;
                self.secrets_len -= 1;
            } else {
                idx += 1;
            }
        }
    }

    fn resolve_reborn(&mut self, wave: &DeathWave, pools: CombatPools<'_>) {
        let templates = pools.templates;
        let mut reborn = 0;
        for (dead, &(position, mut unit)) in wave.units[..wave.len].iter().enumerate() {
            if self.len() == MAX_BOARD_SIZE || !unit.has(Keyword::Reborn, templates) {
                continue;
            }
            let keep_full = unit.reborn_full_enchant();
            unit.gain_undead_attack(self.undead_attack_bonus - wave.undead_bonus_before);
            let flags = if keep_full {
                (unit.flags() | unit.initial_flags()) & !Keyword::Reborn.bit()
            } else {
                unit.initial_flags() & !Keyword::Reborn.bit()
            };
            unit.knight_died(self.knight_deaths - wave.knight_deaths_before, templates);
            unit.sanlayn_scribe_died(
                self.sanlayn_scribe_deaths - wave.sanlayn_deaths_before,
                templates,
            );
            let tpl = unit.tpl(templates);
            let (attack, health) = if keep_full {
                (unit.attack, unit.health.saturating_add(unit.damage).max(1))
            } else if let Some(mut knight) = tpl.eternal_knight {
                knight.previous_deaths = u32::try_from(unit.mut_a.max(0)).unwrap_or(0);
                knight.undead_attack_bonus = knight
                    .undead_attack_bonus
                    .saturating_add(self.undead_attack_gained_in_combat);
                let (base_attack, _) = knight.stats_per_death();
                let (bonus_attack, bonus_health) = knight.bonus();
                (
                    base_attack
                        .saturating_add(bonus_attack)
                        .saturating_add(self.eternal_knight_bonus.0),
                    1_i32
                        .saturating_add(bonus_health)
                        .saturating_add(self.eternal_knight_bonus.1),
                )
            } else if let Some(mut scribe) = tpl.sanlayn_scribe {
                scribe.previous_deaths = u32::try_from(unit.mut_a.max(0)).unwrap_or(0);
                let (base_attack, _) = scribe.stats_per_death();
                let (bonus_attack, bonus_health) = scribe.bonus();
                (
                    base_attack.saturating_add(bonus_attack),
                    1_i32.saturating_add(bonus_health),
                )
            } else if tpl.is_whelp {
                (unit.reborn_attack.saturating_add(self.whelp_bonus.0), 1)
            } else if tpl.is_automaton {
                let (step_a, step_h) = if unit.bit(ubits::GOLDEN) {
                    (8_u32, 4_u32)
                } else {
                    (4_u32, 2_u32)
                };
                let bonus_a =
                    i32::try_from(step_a.saturating_mul(self.automaton_count)).unwrap_or(i32::MAX);
                let bonus_h =
                    i32::try_from(step_h.saturating_mul(self.automaton_count)).unwrap_or(i32::MAX);
                (
                    unit.reborn_attack.saturating_add(bonus_a),
                    1_i32.saturating_add(bonus_h),
                )
            } else {
                (unit.reborn_attack, 1)
            };
            let shield_hits = if flags & Keyword::TorethShield.bit() != 0 {
                3
            } else {
                u8::from(flags & Keyword::DivineShield.bit() != 0)
            };
            let mut copy = unit;
            copy.attack = attack;
            copy.health = health;
            copy.damage = 0;
            copy.set_bit(ubits::LETHAL_HIT, false);
            copy.set_bit(ubits::SHIELD_LOST, false);
            copy.set_bit(ubits::VENOMOUS_LOST, false);
            copy.took_damage_events = 0;
            copy.set_flags(flags);
            copy.set_initial_flags(flags);
            copy.set_shield_hits(shield_hits);
            copy.set_bit(ubits::FRAGRANT_PHYLACTERY, false);
            copy.deaths_since_avenge = 0;
            copy.pending_attacks = 0;
            copy.reaction_order = 0;
            copy.killed_by = 0;
            copy.set_bit(ubits::KILLED_BY_ATTACK, false);
            copy.set_bit(ubits::SOC_CONSUMED, true);
            if !keep_full {
                copy.salvage_slots = [NO_SLOT; 2];
                copy.set_salvage_len(0);
                copy.granted_drs = [0; 2];
                copy.set_granted_dr_len(0);
                copy.dr_overflow_slot |= 0xF0;
                copy.leapfrogger_normal = 0;
                copy.leapfrogger_golden = 0;
                copy.blood_gem_atk = 0;
                copy.blood_gem_hp = 0;
                Unit::init_mut_fields(&mut copy, tpl);
                if tpl.combat_mission.is_some() {
                    copy.mut_b = unit.mut_b;
                }
                if tpl.eternal_knight.is_some() || tpl.sanlayn_scribe.is_some() {
                    copy.mut_a = unit.mut_a;
                }
            }
            let insert_at = (position + wave.tokens_through[dead] + reborn).min(self.len());
            if let Some(reborn_pos) = self.insert(insert_at, copy, pools) {
                reborn += 1;
                self.trigger_on_reborn(reborn_pos, pools);
            }
        }
        if self.next_attacker_idx() >= self.len() {
            self.next_attacker = 0;
        }
    }

    #[cfg(test)]
    fn resolve_deaths(
        &mut self,
        opposing: &mut Self,
        pools: CombatPools<'_>,
        random: &mut TrialRandom,
        issued: &mut u16,
    ) {
        let mut wave = self.remove_dead(pools.templates);
        self.record_deaths(opposing, &wave, &DeathWave::default(), pools, random);
        self.resolve_deathrattles_and_avenge(
            opposing,
            &mut wave,
            &DeathWave::default(),
            pools,
            random,
            issued,
        );
        if pools.static_effects[usize::from(self.side_index)].season_15 {
            self.awaken_deity(pools, random);
            self.resolve_reborn(&wave, pools);
        } else {
            self.resolve_reborn(&wave, pools);
            self.awaken_deity(pools, random);
        }
    }

    fn aberration_died(&mut self, position: usize, unit: Unit) {
        if self.deity_packed != 0 {
            self.last_aberration_death_slot = position as u8;
            self.deity_remaining = self.deity_remaining.saturating_sub(1);
        }
        let index = usize::from(self.dead_aberration_count);
        if unit.deity().is_none()
            && index < self.dead_aberration_slots.len()
            && let Some(pool_idx) = self.alloc_side_unit(Self::clean_revivable_copy(unit))
        {
            self.dead_aberration_slots[index] = pool_idx;
            self.dead_aberration_count += 1;
        }
    }

    /// Secret Deity: once enough Aberrations die, awaken at the position for this ruleset.
    fn awaken_deity(&mut self, pools: CombatPools<'_>, random: &mut TrialRandom) {
        let Some(deity) = self.deity() else {
            return;
        };
        if self.bbit(bbits::DEITY_AWAKENED) || deity.remaining > 0 || self.len() == MAX_BOARD_SIZE {
            return;
        }
        self.set_bbit(bbits::DEITY_AWAKENED, true);
        self.set_bbit(bbits::DEITY_EVER_AWAKENED, true);
        let attack = deity.attack.max(0);
        let mut recipients = [0_usize; MAX_BOARD_SIZE];
        let mut others = 0;
        for (index, unit) in self.slots[..self.len()].iter().enumerate() {
            if !unit.is_dead() {
                recipients[others] = index;
                others += 1;
            }
        }
        let mut deity_flags = 0_u16;
        if deity.kind == DeityKind::NZoth {
            deity_flags |= Keyword::Taunt.bit();
        }
        if pools.static_effects[usize::from(self.side_index)].evil_experiment {
            deity_flags |= Keyword::Reborn.bit();
        }
        let mut deity_unit = Unit {
            tribes: Tribe::Aberration.bit(),
            attack,
            reborn_attack: if deity.golden { 2 } else { 1 },
            health: deity.health.max(1),
            tier_and_dr_len: 1,
            ..Unit::default()
        };
        deity_unit.set_flags(deity_flags);
        deity_unit.set_initial_flags(deity_flags);
        deity_unit.set_bit(ubits::GOLDEN, deity.golden);
        deity_unit.set_deity(Some((deity.kind, deity.golden)));
        let position = if pools.static_effects[usize::from(self.side_index)].season_15 {
            self.len().min(usize::from(self.last_aberration_death_slot))
        } else {
            self.len()
        };
        let Some(inserted_idx) = self.insert(position, deity_unit, pools) else {
            return;
        };
        if deity.kind != DeityKind::CThun || others == 0 {
            return;
        }
        // C'Thun: its stats, doubled when golden, split evenly; the remainder goes one point
        // each to distinct random minions. Apply combined attack+health per minion in one grant
        // so stat-gain listeners fire once per recipient.
        let factor = if deity.golden { 2 } else { 1 };
        let deity_unit = self.slots[inserted_idx];
        let count = others as i32;
        let mut atk_gains = [0_i32; MAX_BOARD_SIZE];
        let mut hp_gains = [0_i32; MAX_BOARD_SIZE];
        for (total, gains) in [
            (deity_unit.attack.saturating_mul(factor), &mut atk_gains),
            (deity_unit.health.saturating_mul(factor), &mut hp_gains),
        ] {
            let base = total / count;
            let mut order = recipients;
            let extra = (total - base * count) as usize;
            for pick in 0..extra {
                let chosen = pick + random.choose((others - pick) as u8) as usize;
                order.swap(pick, chosen);
            }
            for (rank, &index) in order.iter().take(others).enumerate() {
                gains[index] = base + i32::from(rank < extra);
            }
        }
        for &index in &recipients[..others] {
            let a = atk_gains[index];
            let h = hp_gains[index];
            if a > 0 || h > 0 {
                let current = index + usize::from(index >= inserted_idx);
                self.grant_stats(current, a, h, pools.templates);
            }
        }
    }

    fn tribe_targets(
        &self,
        tribe: Tribe,
        exclude: Option<usize>,
        limit: usize,
        random: &mut TrialRandom,
    ) -> impl Iterator<Item = usize> + use<> {
        let mut candidates = [0; MAX_BOARD_SIZE];
        let mut count = 0;
        for (index, unit) in self.slots[..self.len()].iter().enumerate() {
            if !unit.is_dead() && Some(index) != exclude && unit.is_tribe(tribe) {
                candidates[count] = index;
                count += 1;
            }
        }
        if limit < count {
            for index in 0..limit {
                let selected = index + random.choose((count - index) as u8) as usize;
                candidates.swap(index, selected);
            }
        }
        candidates.into_iter().take(limit.min(count))
    }

    #[allow(clippy::too_many_arguments)]
    fn friendly_deathrattle(
        &mut self,
        effect: FriendlyDeathrattle,
        source: Unit,
        insert_pos: usize,
        opposing: &mut Self,
        opposing_wave: &DeathWave,
        pools: CombatPools<'_>,
        random: &mut TrialRandom,
        issued: &mut u16,
    ) -> usize {
        let templates = pools.templates;
        let static_effects = pools.static_effects[usize::from(self.side_index)];
        let mut spawned = 0;
        match effect {
            FriendlyDeathrattle::ImproveUndeadAttack { attack } => {
                self.improve_undead_attack(u32::from(attack));
            }
            FriendlyDeathrattle::BuffWarband { attack, health } => {
                for idx in 0..self.len() {
                    if !self.slots[idx].is_dead() {
                        self.grant_stats(idx, i32::from(attack), i32::from(health), templates);
                    }
                }
            }
            FriendlyDeathrattle::BuffUndead { attack, health } => {
                for index in self.tribe_targets(Tribe::Undead, None, 1, random) {
                    self.grant_stats(index, i32::from(attack), i32::from(health), templates);
                }
            }
            FriendlyDeathrattle::GrantKeyword {
                tribe,
                keyword,
                count,
            } => {
                for index in self.tribe_targets(tribe, None, count.get().into(), random) {
                    self.grant_bonus_keyword(index, keyword, templates, random);
                }
            }
            FriendlyDeathrattle::ImproveBloodGems { attack, health } => {
                self.improve_blood_gems(attack, health);
            }
            FriendlyDeathrattle::BuffRandomTribe {
                tribe,
                attack,
                health,
            } => {
                for index in self.tribe_targets(tribe, None, 1, random) {
                    self.grant_stats(index, i32::from(attack), i32::from(health), templates);
                }
            }
            FriendlyDeathrattle::GiveOwnAttackToRandomAlly => {
                let mut candidates = [0_usize; MAX_BOARD_SIZE];
                let mut count = 0;
                for (index, unit) in self.slots[..self.len()].iter().enumerate() {
                    if unit.serial != source.serial && !unit.is_dead() {
                        candidates[count] = index;
                        count += 1;
                    }
                }
                if count > 0 {
                    let chosen = candidates[random.choose(count as u8) as usize];
                    self.grant_stats(chosen, source.attack.max(0), 0, templates);
                }
            }
            FriendlyDeathrattle::GiveOwnMaxHealthToRandomAlly => {
                let mut candidates = [0_usize; MAX_BOARD_SIZE];
                let mut count = 0;
                for (index, unit) in self.slots[..self.len()].iter().enumerate() {
                    if unit.serial != source.serial && !unit.is_dead() {
                        candidates[count] = index;
                        count += 1;
                    }
                }
                if count > 0 {
                    let chosen = candidates[random.choose(count as u8) as usize];
                    let max_health = source.health.saturating_add(source.damage).max(0);
                    self.grant_stats(chosen, 0, max_health, templates);
                }
            }
            FriendlyDeathrattle::SummonGolemWithOwnStats
            | FriendlyDeathrattle::SummonGolemWithDoubleOwnStats => {
                if self.len() < MAX_BOARD_SIZE {
                    let mult =
                        if matches!(effect, FriendlyDeathrattle::SummonGolemWithDoubleOwnStats) {
                            2_i32
                        } else {
                            1_i32
                        };
                    let attack = source.attack.max(0).saturating_mul(mult);
                    let health = source
                        .health
                        .saturating_add(source.damage)
                        .max(1)
                        .saturating_mul(mult);
                    let golem = Unit {
                        attack,
                        reborn_attack: attack,
                        health,
                        tier_and_dr_len: 1,
                        ..Unit::default()
                    };
                    if self
                        .insert(insert_pos.min(self.len()), golem, pools)
                        .is_some()
                    {
                        spawned += 1;
                    }
                }
            }
            FriendlyDeathrattle::SummonBeetles {
                count,
                taunt,
                buff_attack,
                buff_health,
            } => {
                if buff_attack > 0 || buff_health > 0 {
                    self.improve_beetles(buff_attack, buff_health, templates);
                }
                for _ in 0..count.get() {
                    let beetle = self.make_beetle(taunt);
                    if self
                        .insert((insert_pos + spawned).min(self.len()), beetle, pools)
                        .is_some()
                    {
                        spawned += 1;
                    }
                }
            }
            FriendlyDeathrattle::BuffBeastsThisCombat { attack, health } => {
                self.improve_beasts_wherever(i32::from(attack), i32::from(health), templates);
            }
            FriendlyDeathrattle::CastGoldrinnBlessing { count } => {
                for _ in 0..count.get() {
                    self.cast_combat_spell(CombatSpell::GoldrinnBlessing, pools, random, true);
                }
            }
            FriendlyDeathrattle::TastyLobster { golden } => {
                let scale = u32::from(self.tasty_lobster_level).saturating_add(1);
                let (base_atk, base_hp) = if golden {
                    (4_u32, 2_u32)
                } else {
                    (2_u32, 1_u32)
                };
                let atk = i32::try_from(base_atk.saturating_mul(scale)).unwrap_or(i32::MAX);
                let hp = i32::try_from(base_hp.saturating_mul(scale)).unwrap_or(i32::MAX);
                if let Some(index) = self.tribe_targets(Tribe::Beast, None, 1, random).next() {
                    self.grant_stats(index, atk, hp, templates);
                }
                self.tasty_lobster_level = self.tasty_lobster_level.saturating_add(1);
            }
            FriendlyDeathrattle::SummonStrikerHand => {
                let mut idx = 0;
                while idx < usize::from(self.hand_len) && self.len() < MAX_BOARD_SIZE {
                    if self.hand_owners[idx] == source.serial {
                        let unit = self.take_hand_for_summon(idx);
                        if self
                            .insert((insert_pos + spawned).min(self.len()), unit, pools)
                            .is_some()
                        {
                            spawned += 1;
                        }
                    } else {
                        idx += 1;
                    }
                }
            }
            FriendlyDeathrattle::SummonHighestHealthFromHand {
                count,
                give_divine_shield,
                murloc_only,
            } => {
                for _ in 0..count.get() {
                    let hand_len = usize::from(self.hand_len);
                    if self.len() >= MAX_BOARD_SIZE || hand_len == 0 {
                        break;
                    }
                    let Some(best_hp) = self.hand[..hand_len]
                        .iter()
                        .filter(|unit| !murloc_only || unit.is_tribe(Tribe::Murloc))
                        .map(|unit| unit.health)
                        .max()
                    else {
                        break;
                    };
                    let mut ties = [0_usize; MAX_HAND_SIZE];
                    let mut tie_count = 0;
                    for (index, unit) in self.hand[..hand_len].iter().enumerate() {
                        if (!murloc_only || unit.is_tribe(Tribe::Murloc)) && unit.health == best_hp
                        {
                            ties[tie_count] = index;
                            tie_count += 1;
                        }
                    }
                    let chosen = ties[random.choose(tie_count as u8) as usize];
                    let mut unit = self.take_hand_for_summon(chosen);
                    if give_divine_shield {
                        unit.grant_divine_shield();
                    }
                    if self
                        .insert((insert_pos + spawned).min(self.len()), unit, pools)
                        .is_some()
                    {
                        spawned += 1;
                    }
                }
            }
            FriendlyDeathrattle::SummonRandomDeathrattle { count } => {
                if !pools.deathrattle.is_empty() {
                    let pool_len = pools.deathrattle.len().min(u8::MAX as usize) as u8;
                    for _ in 0..count.get() {
                        let mut unit = pools.deathrattle[random.choose(pool_len) as usize];
                        unit = self.prepare_pool_unit(unit, templates);
                        if self
                            .insert((insert_pos + spawned).min(self.len()), unit, pools)
                            .is_some()
                        {
                            spawned += 1;
                        }
                    }
                }
            }
            FriendlyDeathrattle::SummonLowerTier => {
                let target_tier = source.tier().saturating_sub(1).max(1);
                if let Some(unit) = pick_pool_unit(pools.shop, |u| u.tier() == target_tier, random)
                    .or_else(|| pick_pool_unit(pools.shop, |u| u.tier() <= target_tier, random))
                {
                    let unit = self.prepare_pool_unit(unit, templates);
                    if self
                        .insert((insert_pos + spawned).min(self.len()), unit, pools)
                        .is_some()
                    {
                        spawned += 1;
                    }
                }
            }
            FriendlyDeathrattle::Leapfrogger { attack, health } => {
                self.trigger_leapfrogger(attack, health, pools, random);
            }
            FriendlyDeathrattle::SummonDeadAberrations { count } => {
                let n = usize::from(self.dead_aberration_count).min(usize::from(count.get()));
                for idx in 0..n {
                    if self.len() >= MAX_BOARD_SIZE {
                        break;
                    }
                    let copy = self.side_pool[usize::from(self.dead_aberration_slots[idx])];
                    if self
                        .insert((insert_pos + spawned).min(self.len()), copy, pools)
                        .is_some()
                    {
                        spawned += 1;
                    }
                }
            }
            FriendlyDeathrattle::SummonFirstDeadMechs { count } => {
                let n = usize::from(self.dead_mech_count).min(usize::from(count.get()));
                for idx in 0..n {
                    if self.len() >= MAX_BOARD_SIZE {
                        break;
                    }
                    let mut copy = self.side_pool[usize::from(self.dead_mech_slots[idx])];
                    if copy.tpl(templates).is_automaton {
                        let (step_a, step_h) = if copy.bit(ubits::GOLDEN) {
                            (8_u32, 4_u32)
                        } else {
                            (4_u32, 2_u32)
                        };
                        let bonus_a = i32::try_from(step_a.saturating_mul(self.automaton_count))
                            .unwrap_or(i32::MAX);
                        let bonus_h = i32::try_from(step_h.saturating_mul(self.automaton_count))
                            .unwrap_or(i32::MAX);
                        copy.add_stats(bonus_a, bonus_h);
                    }
                    if self
                        .insert((insert_pos + spawned).min(self.len()), copy, pools)
                        .is_some()
                    {
                        spawned += 1;
                    }
                }
            }
            FriendlyDeathrattle::BuffDeity { attack, health } => {
                self.buff_deity_stats(attack, health, templates);
            }
            FriendlyDeathrattle::BuffDeityByDiscards { base, per_discard } => {
                let gain = scaled_stat(base, per_discard, self.discarded_this_game);
                self.buff_deity_stat_delta(gain, gain, templates);
            }
            FriendlyDeathrattle::GiveMaxStatsToDeity { multiplier } => {
                // Patch 37.2.2: Timewarped Spawn of N'Zoth gives its maximum Attack to your Deity.
                let mult = i32::from(multiplier.get());
                let max_atk = source.attack.max(0).saturating_mul(mult);
                self.buff_deity_stat_delta(max_atk, 0, templates);
            }
            FriendlyDeathrattle::SummonTentaclesWithOwnAttack {
                count,
                attack_multiplier,
            } => {
                let mult = i32::from(attack_multiplier.get());
                let atk = 1_i32.saturating_add(source.attack.max(0).saturating_mul(mult));
                for _ in 0..count.get() {
                    if self.len() >= MAX_BOARD_SIZE {
                        break;
                    }
                    let token = Unit {
                        attack: atk,
                        reborn_attack: atk,
                        health: 1,
                        tier_and_dr_len: 1,
                        tribes: Tribe::Aberration.bit(),
                        ..Unit::default()
                    };
                    if self
                        .insert((insert_pos + spawned).min(self.len()), token, pools)
                        .is_some()
                    {
                        spawned += 1;
                    }
                }
            }
            FriendlyDeathrattle::BuffEachTribe { attack, health } => {
                self.buff_random_per_distinct_tribe(
                    i32::from(attack),
                    i32::from(health),
                    None,
                    templates,
                    random,
                );
            }
            FriendlyDeathrattle::ElementiumSquirrelBomb { damage_per_mech } => {
                let damage = i32::from(damage_per_mech);
                for _ in 0..self.mechs_died_this_combat {
                    let mut candidates = [0_usize; MAX_BOARD_SIZE];
                    let mut count = 0;
                    for (idx, enemy) in opposing.slots[..opposing.len()].iter().enumerate() {
                        if !enemy.is_dead() {
                            candidates[count] = idx;
                            count += 1;
                        }
                    }
                    if count == 0 {
                        break;
                    }
                    let target = candidates[usize::from(random.choose(count as u8))];
                    opposing.receive_effect_damage(target, damage, source.serial, pools);
                }
            }
            FriendlyDeathrattle::GrantWindfuryShieldTaunt { count } => {
                let mut candidates = [0_usize; MAX_BOARD_SIZE];
                let mut total = 0;
                for (idx, unit) in self.slots[..self.len()].iter().enumerate() {
                    if !unit.is_dead() {
                        candidates[total] = idx;
                        total += 1;
                    }
                }
                let picks = total.min(usize::from(count.get()));
                for pick in 0..picks {
                    let choice = pick + usize::from(random.choose((total - pick) as u8));
                    candidates.swap(pick, choice);
                    let pos = candidates[pick];
                    for kw in [Keyword::Windfury, Keyword::Taunt, Keyword::DivineShield] {
                        self.grant_bonus_keyword(pos, kw, templates, random);
                    }
                }
            }
            FriendlyDeathrattle::MakeRightmostGolden { count } => {
                let mut converted = 0_u8;
                for idx in (0..self.len()).rev() {
                    if converted >= count.get() {
                        break;
                    }
                    if !self.slots[idx].is_dead() && !self.slots[idx].bit(ubits::GOLDEN) {
                        self.make_golden(idx, pools);
                        converted += 1;
                    }
                }
            }
            FriendlyDeathrattle::SummonRandomUndead { count } => {
                if !pools.undead.is_empty() {
                    let pool_len = pools.undead.len().min(u8::MAX as usize) as u8;
                    for _ in 0..count.get() {
                        let unit = self.prepare_pool_unit(
                            pools.undead[random.choose(pool_len) as usize],
                            templates,
                        );
                        if self
                            .insert((insert_pos + spawned).min(self.len()), unit, pools)
                            .is_some()
                        {
                            spawned += 1;
                        }
                    }
                }
            }
            FriendlyDeathrattle::SalvagerResummon => {
                for &slot_idx in &source.salvage_slots[..usize::from(source.salvage_len())] {
                    if self.len() == MAX_BOARD_SIZE {
                        break;
                    }
                    if slot_idx != NO_SLOT && usize::from(slot_idx) < usize::from(self.saved_len) {
                        let copy =
                            self.side_pool[usize::from(self.saved_slots[usize::from(slot_idx)])];
                        if self
                            .insert((insert_pos + spawned).min(self.len()), copy, pools)
                            .is_some()
                        {
                            spawned += 1;
                        }
                    }
                }
            }
            FriendlyDeathrattle::SummonSkyPirate { count, golden } => {
                let (atk, hp) = if golden { (2, 2) } else { (1, 1) };
                for _ in 0..count.get() {
                    let mut token = Unit {
                        attack: atk,
                        reborn_attack: atk,
                        health: hp,
                        tier_and_dr_len: 1,
                        tribes: Tribe::Pirate.bit(),
                        template: TPL_SKY_PIRATE,
                        ..Unit::default()
                    };
                    token.set_bit(ubits::GOLDEN, golden);
                    token.queue_attacks(1, issued);
                    if self
                        .insert((insert_pos + spawned).min(self.len()), token, pools)
                        .is_some()
                    {
                        spawned += 1;
                    }
                }
            }
            FriendlyDeathrattle::BuffOtherTribe {
                tribe,
                attack,
                health,
            } => {
                for idx in 0..self.len() {
                    if !self.slots[idx].is_dead()
                        && self.slots[idx].serial != source.serial
                        && self.slots[idx].is_tribe(tribe)
                    {
                        self.grant_stats(idx, i32::from(attack), i32::from(health), templates);
                    }
                }
            }
            FriendlyDeathrattle::BuffWhelpsThisGame { attack, health } => {
                self.buff_whelps_this_game(i32::from(attack), i32::from(health), templates);
            }
            FriendlyDeathrattle::MagnetizeVolumizer { count } => {
                self.magnetize_random_volumizer(None, usize::from(count.get()), templates, random);
            }
            FriendlyDeathrattle::SummonRandomBattlecryAndGet { count } => {
                for _ in 0..count.get() {
                    if let Some(unit) =
                        pick_pool_unit(pools.shop, |u| u.tpl(templates).has_battlecry, random)
                    {
                        let unit = self.prepare_pool_unit(unit, templates);
                        self.add_to_hand(unit, pools);
                        if self
                            .insert((insert_pos + spawned).min(self.len()), unit, pools)
                            .is_some()
                        {
                            spawned += 1;
                        }
                    }
                }
            }
            FriendlyDeathrattle::SummonRandomUndeadCreationAndGet { count } => {
                if !pools.undead_creations.is_empty() {
                    let pool_len = pools.undead_creations.len().min(u8::MAX as usize) as u8;
                    for _ in 0..count.get() {
                        let unit = self.prepare_pool_unit(
                            pools.undead_creations[usize::from(random.choose(pool_len))],
                            templates,
                        );
                        self.add_to_hand(unit, pools);
                        if self
                            .insert((insert_pos + spawned).min(self.len()), unit, pools)
                            .is_some()
                        {
                            spawned += 1;
                        }
                    }
                }
            }
            FriendlyDeathrattle::ReplayRememberedElements { repeats } => {
                let remembered = source.tpl(templates).remembered_elements;
                for _ in 0..repeats.get() {
                    for element in [
                        BrukanElement::Earth,
                        BrukanElement::Fire,
                        BrukanElement::Water,
                        BrukanElement::Lightning,
                    ] {
                        if remembered & element.bit() != 0 {
                            execute_brukan_element(
                                self,
                                opposing,
                                element,
                                pools,
                                random,
                                source.serial,
                            );
                        }
                    }
                }
            }
            FriendlyDeathrattle::ShowyCyclist {
                base_attack,
                base_health,
            } => {
                let scale = 1_i32.saturating_add(
                    i32::try_from(self.spells_cast_this_game / 3).unwrap_or(i32::MAX),
                );
                let atk = i32::from(base_attack).saturating_mul(scale);
                let hp = i32::from(base_health).saturating_mul(scale);
                for idx in 0..self.len() {
                    if !self.slots[idx].is_dead() && self.slots[idx].is_tribe(Tribe::Naga) {
                        self.grant_stats(idx, atk, hp, templates);
                    }
                }
            }
            FriendlyDeathrattle::BuffElementalsByPlayed {
                base_attack,
                base_health,
                per_elemental_attack,
                per_elemental_health,
            } => {
                let gain_atk =
                    scaled_stat(base_attack, per_elemental_attack, self.elementals_played);
                let gain_hp =
                    scaled_stat(base_health, per_elemental_health, self.elementals_played);
                for index in 0..self.len() {
                    if !self.slots[index].is_dead() && self.slots[index].is_tribe(Tribe::Elemental)
                    {
                        self.grant_stats(index, gain_atk, gain_hp, templates);
                    }
                }
            }
            FriendlyDeathrattle::SummonBeastByTavernSpells {
                base,
                per_spell,
                tier,
            } => {
                let stats = scaled_stat(base, per_spell, self.tavern_spells_cast_this_game);
                let token = Unit {
                    attack: stats,
                    reborn_attack: stats,
                    health: stats.max(1),
                    tier_and_dr_len: tier.min(7),
                    tribes: Tribe::Beast.bit(),
                    ..Unit::default()
                };
                if self
                    .insert(insert_pos.min(self.len()), token, pools)
                    .is_some()
                {
                    spawned += 1;
                }
            }
            FriendlyDeathrattle::FacelessConverter {
                base_attack,
                base_health,
            } => {
                let step = u32::from(base_health);
                let spell_bonus = step.saturating_mul(self.tavern_spells_cast_this_game);
                let atk = u16::try_from(u32::from(base_attack).saturating_add(spell_bonus))
                    .unwrap_or(u16::MAX);
                let hp = u16::try_from(u32::from(base_health).saturating_add(spell_bonus))
                    .unwrap_or(u16::MAX);
                self.buff_deity_stats(atk, hp, templates);
            }
            FriendlyDeathrattle::SummonAutomaton { count, golden } => {
                for _ in 0..count.get() {
                    let unit = self.make_automaton(golden);
                    if self
                        .insert((insert_pos + spawned).min(self.len()), unit, pools)
                        .is_some()
                    {
                        spawned += 1;
                    }
                }
            }
            FriendlyDeathrattle::GiveMaxStatsToRandomAlly { repeats } => {
                let max_atk = source.attack.max(0);
                let max_hp = source.health.saturating_add(source.damage).max(0);
                for _ in 0..repeats.get() {
                    let mut candidates = [0_usize; MAX_BOARD_SIZE];
                    let mut count = 0;
                    for (idx, unit) in self.slots[..self.len()].iter().enumerate() {
                        if !unit.is_dead() && unit.serial != source.serial {
                            candidates[count] = idx;
                            count += 1;
                        }
                    }
                    if count > 0 {
                        let chosen = candidates[usize::from(random.choose(count as u8))];
                        self.grant_stats(chosen, max_atk, max_hp, templates);
                    }
                }
            }
            FriendlyDeathrattle::SummonImpsWithOwnMaxStats { count } => {
                let max_atk = source.attack.max(0);
                let max_hp = source.health.saturating_add(source.damage).max(1);
                for _ in 0..count.get() {
                    let token = Unit {
                        attack: max_atk,
                        reborn_attack: max_atk,
                        health: max_hp,
                        tier_and_dr_len: 1,
                        tribes: Tribe::Demon.bit(),
                        ..Unit::default()
                    };
                    if self
                        .insert((insert_pos + spawned).min(self.len()), token, pools)
                        .is_some()
                    {
                        spawned += 1;
                    }
                }
            }
            FriendlyDeathrattle::SummonSkeletonsOverflowUndeadAttack { count, attack } => {
                for _ in 0..count.get() {
                    let atk = add_attack(1, self.undead_attack_bonus);
                    let token = Unit {
                        attack: atk,
                        reborn_attack: atk,
                        health: 1,
                        tier_and_dr_len: 1,
                        tribes: Tribe::Undead.bit(),
                        ..Unit::default()
                    };
                    if self
                        .insert((insert_pos + spawned).min(self.len()), token, pools)
                        .is_some()
                    {
                        spawned += 1;
                    } else {
                        self.improve_undead_attack(u32::from(attack));
                    }
                }
            }
            FriendlyDeathrattle::SummonRandomTribeAndGet { tribe, count } => {
                for _ in 0..count.get() {
                    if let Some(unit) = pick_pool_unit(pools.shop, |u| u.is_tribe(tribe), random) {
                        let unit = self.prepare_pool_unit(unit, templates);
                        self.add_to_hand(unit, pools);
                        if self
                            .insert((insert_pos + spawned).min(self.len()), unit, pools)
                            .is_some()
                        {
                            spawned += 1;
                        }
                    }
                }
            }
            FriendlyDeathrattle::DamageAllAndBuffHealth {
                health,
                damage,
                repeats,
            } => {
                for _ in 0..repeats.get() {
                    for idx in 0..self.len() {
                        if !self.slots[idx].is_dead() {
                            self.grant_stats(idx, 0, i32::from(health), templates);
                            self.receive_effect_damage(
                                idx,
                                i32::from(damage),
                                source.serial,
                                pools,
                            );
                        }
                    }
                }
            }
            FriendlyDeathrattle::KaboomBot { damage, bombs } => {
                let total_dmg = i32::from(damage.saturating_add(static_effects.kaboom_bot_bonus));
                for _ in 0..bombs.get() {
                    let mut candidates = [0_usize; MAX_BOARD_SIZE];
                    let mut count = 0;
                    for (idx, enemy) in opposing.slots[..opposing.len()].iter().enumerate() {
                        if !enemy.is_dead() {
                            candidates[count] = idx;
                            count += 1;
                        }
                    }
                    if count == 0 {
                        break;
                    }
                    let target = candidates[usize::from(random.choose(count as u8))];
                    opposing.receive_effect_damage(target, total_dmg, source.serial, pools);
                }
            }
            FriendlyDeathrattle::ImpulsiveTrickster { repeats } => {
                let max_health = source.health.saturating_add(source.damage).max(0);
                for _ in 0..repeats.get() {
                    if static_effects.impulsive_adjacent {
                        let (adj, count) = self.adjacent_living_slots(source.serial, insert_pos);
                        for &pos in &adj[..count] {
                            self.grant_stats(pos, 0, max_health, templates);
                        }
                    } else {
                        let mut candidates = [0_usize; MAX_BOARD_SIZE];
                        let mut count = 0;
                        for (index, unit) in self.slots[..self.len()].iter().enumerate() {
                            if unit.serial != source.serial && !unit.is_dead() {
                                candidates[count] = index;
                                count += 1;
                            }
                        }
                        if count > 0 {
                            let chosen = candidates[random.choose(count as u8) as usize];
                            self.grant_stats(chosen, 0, max_health, templates);
                        }
                    }
                }
            }
            FriendlyDeathrattle::BuffOtherMinions { attack, health } => {
                let extra_hp = if matches!(
                    source.tpl(templates).on_ally_stat_gain,
                    Some(OnAllyStatGainEffect::ImproveSelfDrHealth { .. })
                ) {
                    source.mut_a
                } else {
                    0
                };
                self.buff_other_minions(
                    source.serial,
                    i32::from(attack),
                    i32::from(health).saturating_add(extra_hp),
                    templates,
                );
            }
            FriendlyDeathrattle::FlourishingFrostling => {
                let token = self.make_flourishing_frostling();
                if self
                    .insert((insert_pos + spawned).min(self.len()), token, pools)
                    .is_some()
                {
                    spawned += 1;
                }
            }
            FriendlyDeathrattle::SummonScallywag { golden } => {
                let token = Self::make_scallywag(golden, pools.granted_drs);
                if self
                    .insert((insert_pos + spawned).min(self.len()), token, pools)
                    .is_some()
                {
                    spawned += 1;
                }
            }
            FriendlyDeathrattle::TriggerAdjacentDeathrattles { both_neighbors } => {
                let (adj, adj_count) = self.adjacent_living_slots(source.serial, insert_pos);
                let mut target_serials = [0_u16; 2];
                let mut count = 0_usize;
                for &pos in &adj[..adj_count] {
                    let candidate = self.slots[pos];
                    if candidate.has_any_deathrattle()
                        && !self.is_warghoul(&candidate, pools.spawns)
                    {
                        target_serials[count] = candidate.serial;
                        count += 1;
                    }
                }
                if count > 0 {
                    let static_effects = pools.static_effects[usize::from(self.side_index)];
                    let adj_repeats = self.deathrattle_repeats(static_effects, templates);
                    let trigger_serial =
                        |board: &mut Board,
                         serial: u16,
                         opposing: &mut Board,
                         random: &mut TrialRandom,
                         issued: &mut u16| {
                            if let Some((pos, carrier)) = board.slots[..board.len()]
                                .iter()
                                .enumerate()
                                .find(|(_, u)| !u.is_dead() && u.serial == serial)
                                .map(|(pos, &u)| (pos, u))
                            {
                                board.trigger_unit_deathrattles(
                                    carrier,
                                    pos + 1,
                                    opposing,
                                    opposing_wave,
                                    pools,
                                    adj_repeats,
                                    random,
                                    issued,
                                );
                            }
                        };
                    if both_neighbors {
                        for &serial in &target_serials[..count] {
                            trigger_serial(self, serial, opposing, random, issued);
                        }
                    } else {
                        let chosen = target_serials[usize::from(random.choose(count as u8))];
                        trigger_serial(self, chosen, opposing, random, issued);
                    }
                }
            }
            FriendlyDeathrattle::TriggerAdjacentBattlecry { both_neighbors } => {
                let (adj, adj_count) = self.adjacent_living_slots(source.serial, insert_pos);
                let mut targets = [0_usize; 2];
                let mut count = 0_usize;
                for &pos in &adj[..adj_count] {
                    if self.slots[pos].tpl(templates).has_battlecry {
                        targets[count] = pos;
                        count += 1;
                    }
                }
                if count > 0 {
                    if both_neighbors {
                        for &pos in &targets[..count] {
                            self.trigger_unit_battlecry(pos, pools, random);
                        }
                    } else {
                        let chosen = targets[usize::from(random.choose(count as u8))];
                        self.trigger_unit_battlecry(chosen, pools, random);
                    }
                }
            }
            FriendlyDeathrattle::TriggerAdjacentBattlecryTwice => {
                let (adj, adj_count) = self.adjacent_living_slots(source.serial, insert_pos);
                let mut targets = [0_usize; 2];
                let mut count = 0_usize;
                for &pos in &adj[..adj_count] {
                    if self.slots[pos].tpl(templates).has_battlecry {
                        targets[count] = pos;
                        count += 1;
                    }
                }
                for _ in 0..2 {
                    for &pos in &targets[..count] {
                        if pos < self.len() && !self.slots[pos].is_dead() {
                            self.trigger_unit_battlecry(pos, pools, random);
                        }
                    }
                }
            }
            FriendlyDeathrattle::PlayBloodGemsOnQuilboars { gems } => {
                let gems = u32::from(gems.get());
                for pos in 0..self.len() {
                    if !self.slots[pos].is_dead() && self.slots[pos].is_tribe(Tribe::Quilboar) {
                        self.play_blood_gem(pos, gems, templates, random, 0);
                    }
                }
            }
            FriendlyDeathrattle::GrantUndeadNightmare { golden } => {
                self.trigger_grant_undead_nightmare(golden, pools, random);
            }
            FriendlyDeathrattle::DiscardTwoSummonReplicator { golden } => {
                self.trigger_discard_two_summon_replicator(golden, insert_pos, pools);
            }
            FriendlyDeathrattle::GainHandCards { count } => {
                for _ in 0..count.get() {
                    self.trigger_non_minion_hand_add(templates);
                }
            }
            FriendlyDeathrattle::GainLockbox => {
                self.trigger_lockbox_gain(templates);
            }
            FriendlyDeathrattle::GainRandomVolumizer { count } => {
                self.gain_random_volumizer(count.get(), pools, random);
            }
            FriendlyDeathrattle::GainRandomTier6 { count } => {
                self.gain_random_tier6(count.get(), pools, random);
            }
            FriendlyDeathrattle::GainRandomElemental { count } => {
                for _ in 0..count.get() {
                    if let Some(unit) =
                        pick_pool_unit(pools.shop, |u| u.is_tribe(Tribe::Elemental), random)
                    {
                        let unit = self.prepare_pool_unit(unit, templates);
                        self.add_to_hand(unit, pools);
                    }
                }
            }
            FriendlyDeathrattle::GainRandomChromadrake { count } => {
                self.gain_random_chromadrake(count.get(), pools, random);
            }
            FriendlyDeathrattle::ImproveTavernSpells { attack, health } => {
                self.improve_tavern_spells(attack, health);
            }
            FriendlyDeathrattle::CopyKillerToHand { count } => {
                if source.killed_by != 0 {
                    let killer = opposing.slots[..opposing.len()]
                        .iter()
                        .find(|u| u.serial == source.killed_by)
                        .or_else(|| {
                            opposing_wave.units[..opposing_wave.len]
                                .iter()
                                .map(|(_, u)| u)
                                .find(|u| u.serial == source.killed_by)
                        })
                        .copied();
                    if let Some(killer) = killer {
                        let copy = Self::clean_revivable_copy(killer);
                        for _ in 0..count.get() {
                            self.add_to_hand(copy, pools);
                        }
                    }
                }
            }
            FriendlyDeathrattle::CastShiftingTideOnAdjacent { both_neighbors } => {
                let (adj, adj_count) = self.adjacent_living_slots(source.serial, insert_pos);
                if adj_count > 0 {
                    if both_neighbors {
                        let mut target_serials = [0_u16; 2];
                        for i in 0..adj_count {
                            target_serials[i] = self.slots[adj[i]].serial;
                        }
                        for &serial in &target_serials[..adj_count] {
                            if let Some(pos) = self.slots[..self.len()]
                                .iter()
                                .position(|u| u.serial == serial && !u.is_dead())
                            {
                                self.cast_combat_spell(
                                    CombatSpell::ShiftingTide { target: pos },
                                    pools,
                                    random,
                                    true,
                                );
                            }
                        }
                    } else {
                        let chosen = adj[usize::from(random.choose(adj_count as u8))];
                        self.cast_combat_spell(
                            CombatSpell::ShiftingTide { target: chosen },
                            pools,
                            random,
                            true,
                        );
                    }
                }
            }
            FriendlyDeathrattle::GainDivineShield { count } => {
                let mut candidates = [0_usize; MAX_BOARD_SIZE];
                let mut total = 0_usize;
                for (pos, unit) in self.slots[..self.len()].iter().enumerate() {
                    if !unit.is_dead() && !unit.has(Keyword::DivineShield, templates) {
                        candidates[total] = pos;
                        total += 1;
                    }
                }
                let picks = total.min(usize::from(count.get()));
                for pick in 0..picks {
                    let choice = pick + usize::from(random.choose((total - pick) as u8));
                    candidates.swap(pick, choice);
                    self.grant_bonus_keyword(
                        candidates[pick],
                        Keyword::DivineShield,
                        templates,
                        random,
                    );
                }
            }
            FriendlyDeathrattle::SummonRandomLegendary => {
                if let Some(unit) = pick_pool_unit(pools.shop, |u| u.tier() >= 5, random) {
                    let unit = self.prepare_pool_unit(unit, templates);
                    if self
                        .insert((insert_pos + spawned).min(self.len()), unit, pools)
                        .is_some()
                    {
                        spawned += 1;
                    }
                }
            }
            FriendlyDeathrattle::TeammateGainCard | FriendlyDeathrattle::NoOp => {}
        }
        spawned
    }

    fn improve_blood_gems(&mut self, attack: u16, health: u16) {
        self.blood_gem.attack = self.blood_gem.attack.saturating_add(attack.into());
        self.blood_gem.health = self.blood_gem.health.saturating_add(health.into());
    }

    const fn is_bonus_keyword(keyword: Keyword) -> bool {
        matches!(
            keyword,
            Keyword::Taunt
                | Keyword::DivineShield
                | Keyword::Reborn
                | Keyword::Windfury
                | Keyword::Venomous
                | Keyword::Stealth
                | Keyword::Resilient
        )
    }

    fn grant_bonus_keyword(
        &mut self,
        index: usize,
        keyword: Keyword,
        templates: &[UnitTemplate],
        random: &mut TrialRandom,
    ) {
        self.grant_bonus_keyword_depth(index, keyword, templates, Some(random), 0);
    }

    fn grant_bonus_keyword_depth(
        &mut self,
        index: usize,
        keyword: Keyword,
        templates: &[UnitTemplate],
        random: Option<&mut TrialRandom>,
        depth: u8,
    ) {
        let unit = &mut self.slots[index];
        if unit.has(keyword, templates) {
            return;
        }
        if keyword == Keyword::DivineShield {
            unit.grant_divine_shield();
        } else {
            unit.add_flag_bits(keyword.bit());
        }
        if Self::is_bonus_keyword(keyword)
            && depth < 4
            && (self.active_hooks & hooks::BONUS_KEYWORD_GAINED) != 0
        {
            self.notify_bonus_keyword_gained(templates, random, depth);
        }
    }

    fn notify_bonus_keyword_gained(
        &mut self,
        templates: &[UnitTemplate],
        mut random: Option<&mut TrialRandom>,
        depth: u8,
    ) {
        use crate::OnBonusKeywordGainedEffect::*;
        for listener in 0..self.len() {
            if self.slots[listener].is_dead() {
                continue;
            }
            match self.slots[listener].tpl(templates).on_bonus_keyword_gained {
                Some(BuffSelf { attack, health }) => {
                    self.grant_stats(listener, i32::from(attack), i32::from(health), templates);
                }
                Some(BuffWarband { attack, health }) => {
                    for idx in 0..self.len() {
                        if !self.slots[idx].is_dead() {
                            self.grant_stats(idx, i32::from(attack), i32::from(health), templates);
                        }
                    }
                }
                Some(PlayWarbandBloodGems { count }) => {
                    let mut fallback = TrialRandom::seeded(
                        u64::from(self.slots[listener].serial) ^ 0x517c_c1b7_2722_0a95,
                    );
                    let rng = match random.as_deref_mut() {
                        Some(rng) => rng,
                        None => &mut fallback,
                    };
                    // Patch 37.2.2: Voidtouched Geopriestess casts Blood Gems on your other minions.
                    for idx in 0..self.len() {
                        if idx != listener && !self.slots[idx].is_dead() {
                            self.play_blood_gem(
                                idx,
                                u32::from(count.get()),
                                templates,
                                rng,
                                depth + 1,
                            );
                        }
                    }
                }
                None => {}
            }
        }
    }

    fn notify_shield_prevented_damage(&mut self, damage: i32, templates: &[UnitTemplate]) {
        for idx in 0..self.len() {
            let mult = self.slots[idx].tpl(templates).shield_prevented_attack_mult;
            if !self.slots[idx].is_dead() && mult > 0 {
                let gain = damage.saturating_mul(i32::from(mult));
                self.grant_stats(idx, gain, 0, templates);
            }
        }
    }

    #[inline]
    fn receive_effect_damage(
        &mut self,
        target: usize,
        damage: i32,
        source: u16,
        pools: CombatPools<'_>,
    ) -> bool {
        let templates = pools.templates;
        let was_dead = self.slots[target].is_dead();
        let dealt = deal_damage(&mut self.slots[target], damage, source, templates);
        if !dealt
            && self.active_hooks & hooks::SHIELD_PREVENTED_DAMAGE != 0
            && damage > 0
            && !self.slots[target].is_dead()
        {
            self.notify_shield_prevented_damage(damage, templates);
        }
        if dealt && !was_dead && self.active_hooks & hooks::COMBAT_MISSION != 0 {
            self.advance_mission(
                target,
                crate::CombatMissionEvent::DamageTaken,
                damage.clamp(0, i32::from(u16::MAX)) as u16,
                pools,
                true,
            );
        }
        dealt
    }

    #[inline]
    fn strike(
        &mut self,
        source_index: usize,
        enemy: &mut Self,
        target: usize,
        primary: bool,
        pools: CombatPools<'_>,
    ) -> (bool, i32) {
        self.strike_with(
            source_index,
            self.slots[source_index],
            enemy,
            target,
            primary,
            pools,
        )
    }

    #[inline]
    fn strike_with(
        &mut self,
        source_index: usize,
        source: Unit,
        enemy: &mut Self,
        target: usize,
        primary: bool,
        pools: CombatPools<'_>,
    ) -> (bool, i32) {
        let mut damage = source.attack;
        if primary && self.active_hooks & hooks::COMBAT_MISSION != 0 {
            damage = resilient_damage(enemy.slots[target], damage, pools.templates);
        }
        let result = enemy.receive_strike(target, source, primary, pools);
        if result.0 && self.active_hooks & hooks::COMBAT_MISSION != 0 {
            self.advance_mission(
                source_index,
                crate::CombatMissionEvent::StrikeDamageDealt,
                damage.clamp(0, i32::from(u16::MAX)) as u16,
                pools,
                true,
            );
        }
        result
    }

    #[inline]
    fn receive_strike(
        &mut self,
        target: usize,
        source: Unit,
        primary: bool,
        pools: CombatPools<'_>,
    ) -> (bool, i32) {
        let templates = pools.templates;
        let was_dead = self.slots[target].is_dead();
        let (dealt, excess) = if primary {
            attack_hit(&mut self.slots[target], source, templates)
        } else {
            hit(&mut self.slots[target], source, templates)
        };
        if !dealt
            && self.active_hooks & hooks::SHIELD_PREVENTED_DAMAGE != 0
            && source.attack > 0
            && !self.slots[target].is_dead()
        {
            let damage = if primary {
                resilient_damage(self.slots[target], source.attack, templates)
            } else {
                source.attack
            };
            self.notify_shield_prevented_damage(damage, templates);
        }
        if dealt && !was_dead && self.active_hooks & hooks::COMBAT_MISSION != 0 {
            let damage = if primary {
                resilient_damage(self.slots[target], source.attack, templates)
            } else {
                source.attack
            };
            self.advance_mission(
                target,
                crate::CombatMissionEvent::DamageTaken,
                damage.clamp(0, i32::from(u16::MAX)) as u16,
                pools,
                true,
            );
        }
        (dealt, excess)
    }

    #[inline]
    fn credit_effect_damage(&mut self, source: usize, damage: i32, pools: CombatPools<'_>) {
        if self.active_hooks & hooks::COMBAT_MISSION != 0 {
            self.advance_mission(
                source,
                crate::CombatMissionEvent::DamageDealt,
                damage.clamp(0, i32::from(u16::MAX)) as u16,
                pools,
                false,
            );
        }
    }

    fn advance_mission(
        &mut self,
        index: usize,
        event: crate::CombatMissionEvent,
        amount: u16,
        pools: CombatPools<'_>,
        allow_dying: bool,
    ) {
        let unit = &mut self.slots[index];
        let Some(mission) = unit.tpl(pools.templates).combat_mission else {
            return;
        };
        let applies = mission.event == event
            || matches!(
                (mission.event, event),
                (
                    crate::CombatMissionEvent::DamageDealt,
                    crate::CombatMissionEvent::StrikeDamageDealt
                )
            );
        if (!allow_dying && unit.is_dead()) || !applies || unit.mut_b == 0 {
            return;
        }
        unit.mut_b = unit.mut_b.saturating_sub(amount);
        if unit.mut_b == 0 {
            let dead = unit.is_dead();
            match mission.reward {
                crate::CombatMissionReward::GainHandCards { count } => {
                    for _ in 0..count.get() {
                        self.add_to_hand(Unit::default(), pools);
                    }
                }
                crate::CombatMissionReward::ImproveUndeadAttack { attack } => {
                    self.improve_undead_attack(u32::from(attack));
                }
                crate::CombatMissionReward::GainDivineShield => {
                    if !dead {
                        self.grant_bonus_keyword_depth(
                            index,
                            Keyword::DivineShield,
                            pools.templates,
                            None,
                            0,
                        );
                    }
                }
                crate::CombatMissionReward::BuffFriendlyWarband { attack, health } => {
                    let len = self.len();
                    for pos in 0..len {
                        if !self.slots[pos].is_dead() {
                            self.grant_stats(
                                pos,
                                i32::from(attack),
                                i32::from(health),
                                pools.templates,
                            );
                        }
                    }
                }
            }
        }
    }

    fn resolve_shield_loss(&mut self, pools: CombatPools<'_>, random: &mut TrialRandom) {
        let templates = pools.templates;
        let mut lost_slots = [0_usize; MAX_BOARD_SIZE];
        let mut losses = 0_usize;
        let len = self.len();
        for (idx, unit) in self.slots[..len].iter_mut().enumerate() {
            if unit.bit(ubits::SHIELD_LOST) {
                unit.set_bit(ubits::SHIELD_LOST, false);
                lost_slots[losses] = idx;
                losses += 1;
            }
        }
        if losses == 0 {
            return;
        }
        if self.active_hooks & hooks::COMBAT_MISSION != 0 {
            for idx in 0..len {
                self.advance_mission(
                    idx,
                    crate::CombatMissionEvent::FriendlyShieldLost,
                    losses as u16,
                    pools,
                    false,
                );
            }
        }
        if (self.active_hooks & hooks::LOSE_SHIELD) != 0 {
            let len = self.len();
            for pos in 0..len {
                if self.slots[pos].is_dead() {
                    continue;
                }
                match self.slots[pos].tpl(templates).on_lose_shield {
                    Some(OnLoseShieldEffect::ImprovePendingStartOfCombat { attack, health })
                        if !self.slots[pos].bit(ubits::SOC_CONSUMED)
                            && matches!(
                                self.slots[pos].tpl(templates).start_of_combat,
                                Some(StartOfCombat::BuffWarband { .. })
                            ) =>
                    {
                        let delta_a = attack.saturating_mul(losses as u16);
                        let delta_h = health.saturating_mul(losses as u16);
                        self.slots[pos].mut_a =
                            self.slots[pos].mut_a.saturating_add(i32::from(delta_a));
                        self.slots[pos].mut_b = self.slots[pos].mut_b.saturating_add(delta_h);
                    }
                    Some(OnLoseShieldEffect::GainDivineShieldOnOther)
                        if lost_slots[..losses].iter().any(|&slot| slot != pos) =>
                    {
                        self.grant_bonus_keyword(pos, Keyword::DivineShield, templates, random);
                    }
                    Some(OnLoseShieldEffect::BuffWarband { attack, health }) => {
                        let total_atk = i32::from(attack).saturating_mul(losses as i32);
                        let total_hp = i32::from(health).saturating_mul(losses as i32);
                        for idx in 0..len {
                            if !self.slots[idx].is_dead() {
                                self.grant_stats(idx, total_atk, total_hp, templates);
                            }
                        }
                    }
                    Some(OnLoseShieldEffect::ImproveBloodGems { attack, health }) => {
                        let loss_u16 = losses as u16;
                        self.improve_blood_gems(
                            attack.saturating_mul(loss_u16),
                            health.saturating_mul(loss_u16),
                        );
                    }
                    _ => {}
                }
            }
        }
        for &idx in &lost_slots[..losses] {
            if self.mechagon_adapter_charges > 0
                && !self.slots[idx].is_dead()
                && self.slots[idx].is_tribe(Tribe::Mech)
            {
                self.mechagon_adapter_charges -= 1;
                self.grant_bonus_keyword(idx, Keyword::DivineShield, templates, random);
            }
            if self.divine_signet_charges > 0 {
                self.divine_signet_charges -= 1;
                self.trigger_non_minion_hand_add(templates);
            }
        }
    }

    fn make_knight(&self, mut knight: EternalKnight, templates: &[UnitTemplate]) -> Unit {
        knight.previous_deaths = knight.previous_deaths.saturating_add(self.knight_deaths);
        knight.undead_attack_bonus = knight
            .undead_attack_bonus
            .saturating_add(self.undead_attack_gained_in_combat);
        let (attack, health) = knight.stats_per_death();
        let (bonus_attack, bonus_health) = knight.bonus();
        let template = if knight.golden {
            TPL_ETERNAL_KNIGHT_GOLDEN
        } else {
            TPL_ETERNAL_KNIGHT
        };
        let mut unit = Unit {
            attack: attack
                .saturating_add(bonus_attack)
                .saturating_add(self.eternal_knight_bonus.0),
            health: health
                .saturating_add(bonus_health)
                .saturating_add(self.eternal_knight_bonus.1),
            tier_and_dr_len: 2,
            template,
            tribes: Tribe::Undead.bit(),
            ..Unit::default()
        };
        unit.set_bit(ubits::GOLDEN, knight.golden);
        let _ = templates;
        unit.mut_a = i32::try_from(knight.previous_deaths).unwrap_or(i32::MAX);
        unit
    }

    fn prepare_pool_unit(&self, mut unit: Unit, templates: &[UnitTemplate]) -> Unit {
        // Pool units do not need board-side static tribe auras unless inserted via Board::insert.
        let tpl = unit.tpl(templates);
        if let Some(knight) = tpl.eternal_knight {
            return self.make_knight(knight, templates);
        }
        if unit.is_tribe(Tribe::Undead) {
            unit.gain_undead_attack(self.undead_attack_bonus);
        }
        if tpl.sanlayn_scribe.is_some() {
            unit.sanlayn_scribe_died(self.sanlayn_scribe_deaths, templates);
        }
        if tpl.is_whelp {
            unit.add_stats(self.whelp_bonus.0, self.whelp_bonus.1);
        }
        if tpl.is_automaton {
            let (step_a, step_h) = if unit.bit(ubits::GOLDEN) {
                (8_u32, 4_u32)
            } else {
                (4_u32, 2_u32)
            };
            let atk =
                i32::try_from(step_a.saturating_mul(self.automaton_count)).unwrap_or(i32::MAX);
            let hp = i32::try_from(step_h.saturating_mul(self.automaton_count)).unwrap_or(i32::MAX);
            unit.add_stats(atk, hp);
        }
        if tpl.is_volumizer {
            unit.add_stats(self.volumizer_bonus.0, self.volumizer_bonus.1);
        }
        unit
    }

    fn trigger_avenge(
        &mut self,
        last_survivor_serial: u16,
        opposing: &mut Self,
        pools: CombatPools<'_>,
        random: &mut TrialRandom,
        issued: &mut u16,
    ) {
        let templates = pools.templates;
        let static_effects = pools.static_effects[usize::from(self.side_index)];
        if static_effects.tumbling_disaster_avenge_stacks > 0 {
            self.tumbling_avenge_deaths += 1;
            if self.tumbling_avenge_deaths >= 4 {
                self.tumbling_avenge_deaths = 0;
                let step = u16::from(static_effects.tumbling_disaster_avenge_stacks);
                self.tumbling_disaster_bonus.0 =
                    self.tumbling_disaster_bonus.0.saturating_add(step);
                self.tumbling_disaster_bonus.1 =
                    self.tumbling_disaster_bonus.1.saturating_add(step);
            }
        }
        let side_len =
            usize::from(static_effects.side_avenge_len).min(static_effects.side_avenges.len());
        for slot_idx in 0..side_len {
            let Some(avenge) = static_effects.side_avenges[slot_idx] else {
                continue;
            };
            self.side_avenge_deaths[slot_idx] += 1;
            if self.side_avenge_deaths[slot_idx] < avenge.deaths.get() {
                continue;
            }
            self.side_avenge_deaths[slot_idx] = 0;
            match avenge.effect {
                SideAvengeEffect::SummonAttackingWhelp {
                    attack,
                    health,
                    step_attack,
                    step_health,
                } => {
                    let copies = 1 + usize::from(static_effects.hero_power_extra_triggers);
                    for _ in 0..copies {
                        let atk =
                            i32::from(attack.saturating_add(self.side_avenge_atk_step[slot_idx]))
                                .saturating_add(self.whelp_bonus.0);
                        let hp =
                            i32::from(health.saturating_add(self.side_avenge_hp_step[slot_idx]))
                                .saturating_add(self.whelp_bonus.1);
                        let mut whelp = Unit {
                            attack: atk,
                            reborn_attack: atk,
                            health: hp,
                            tier_and_dr_len: 1,
                            tribes: Tribe::Dragon.bit(),
                            template: TPL_WHELP,
                            ..Unit::default()
                        };
                        whelp.queue_attacks(1, issued);
                        self.insert(self.len(), whelp, pools);
                        self.side_avenge_atk_step[slot_idx] =
                            self.side_avenge_atk_step[slot_idx].saturating_add(step_attack);
                        self.side_avenge_hp_step[slot_idx] =
                            self.side_avenge_hp_step[slot_idx].saturating_add(step_health);
                    }
                }
                SideAvengeEffect::DamageHighestHealthEnemy { damage } => {
                    let best_hp = opposing.slots[..opposing.len()]
                        .iter()
                        .filter(|u| !u.is_dead())
                        .map(|u| u.health)
                        .max();
                    if let Some(best_hp) = best_hp {
                        let mut ties = [0_usize; MAX_BOARD_SIZE];
                        let mut tie_count = 0;
                        for (idx, u) in opposing.slots[..opposing.len()].iter().enumerate() {
                            if !u.is_dead() && u.health == best_hp {
                                ties[tie_count] = idx;
                                tie_count += 1;
                            }
                        }
                        if tie_count > 0 {
                            let target = ties[usize::from(random.choose(tie_count as u8))];
                            opposing.receive_effect_damage(target, i32::from(damage), 0, pools);
                        }
                    }
                }
                SideAvengeEffect::SummonAmalgam5050 => {
                    self.push_space_summon(SpaceSummon::Amalgam5050);
                    self.summon_space_effects(pools, random, issued);
                }
                SideAvengeEffect::TriggerFriendlyBattlecry => {
                    let mut candidates = [0_usize; MAX_BOARD_SIZE];
                    let mut count = 0;
                    for (idx, u) in self.slots[..self.len()].iter().enumerate() {
                        if !u.is_dead() && u.tpl(templates).has_battlecry {
                            candidates[count] = idx;
                            count += 1;
                        }
                    }
                    if count > 0 {
                        let chosen = candidates[usize::from(random.choose(count as u8))];
                        self.trigger_unit_battlecry(chosen, pools, random);
                    }
                }
                SideAvengeEffect::SummonTauntBeetles { count } => {
                    for _ in 0..count.get() {
                        let beetle = self.make_beetle(true);
                        self.insert(self.len(), beetle, pools);
                    }
                }
                SideAvengeEffect::BuffWarband { attack, health } => {
                    for idx in 0..self.len() {
                        if !self.slots[idx].is_dead() {
                            self.grant_stats(idx, i32::from(attack), i32::from(health), templates);
                        }
                    }
                }
                SideAvengeEffect::ShareRightmostAttackToDragon => {
                    if let Some(rightmost) =
                        self.slots[..self.len()].iter().rposition(|u| !u.is_dead())
                    {
                        let atk = self.slots[rightmost].attack.max(0);
                        if let Some(target) = self
                            .tribe_targets(Tribe::Dragon, Some(rightmost), 1, random)
                            .next()
                        {
                            self.grant_stats(target, atk, 0, templates);
                        }
                    }
                }
                SideAvengeEffect::BuffWarbandAndDamage {
                    attack,
                    health,
                    damage,
                } => {
                    for idx in 0..self.len() {
                        if !self.slots[idx].is_dead() {
                            self.grant_stats(idx, i32::from(attack), i32::from(health), templates);
                            self.receive_effect_damage(idx, i32::from(damage), 0, pools);
                        }
                    }
                }
                SideAvengeEffect::ImproveBloodGems { attack, health } => {
                    self.improve_blood_gems(attack, health);
                }
                SideAvengeEffect::GiveRandomUndeadReborn => {
                    let mut candidates = [0_usize; MAX_BOARD_SIZE];
                    let mut count = 0;
                    for (idx, u) in self.slots[..self.len()].iter().enumerate() {
                        if !u.is_dead()
                            && u.is_tribe(Tribe::Undead)
                            && !u.has(Keyword::Reborn, templates)
                        {
                            candidates[count] = idx;
                            count += 1;
                        }
                    }
                    if count == 0 {
                        for (idx, u) in self.slots[..self.len()].iter().enumerate() {
                            if !u.is_dead() && u.is_tribe(Tribe::Undead) {
                                candidates[count] = idx;
                                count += 1;
                            }
                        }
                    }
                    if count > 0 {
                        let chosen = candidates[usize::from(random.choose(count as u8))];
                        self.slots[chosen].add_flag_bits(Keyword::Reborn.bit());
                    }
                }
                SideAvengeEffect::ImproveTavernSpells { attack, health } => {
                    self.improve_tavern_spells(attack, health);
                }
                SideAvengeEffect::GainRandomMagnetic => {
                    if let Some(unit) =
                        pick_pool_unit(pools.shop, |u| u.tpl(templates).is_magnetic, random)
                    {
                        let unit = self.prepare_pool_unit(unit, templates);
                        self.add_to_hand(unit, pools);
                    }
                }
            }
        }
        for index in 0..self.len() {
            let Some(avenge) = self.slots[index].tpl(templates).avenge.filter(|_| {
                !self.slots[index].is_dead() && self.slots[index].serial <= last_survivor_serial
            }) else {
                continue;
            };
            {
                let survivor = &mut self.slots[index];
                survivor.deaths_since_avenge = (survivor.deaths_since_avenge & 0xC0)
                    | ((survivor.deaths_since_avenge & 0x3F) + 1);
                if (survivor.deaths_since_avenge & 0x3F) < avenge.deaths.get() {
                    continue;
                }
                survivor.deaths_since_avenge &= 0xC0;
            }
            match avenge.effect {
                AvengeEffect::DivineShield => {
                    self.grant_bonus_keyword(index, Keyword::DivineShield, templates, random);
                }
                AvengeEffect::ShieldAndAttack { attacks } => {
                    self.grant_bonus_keyword(index, Keyword::DivineShield, templates, random);
                    self.slots[index].queue_attacks(attacks.get(), issued);
                }
                AvengeEffect::SummonEternalKnight(knight) => {
                    if self.len() < MAX_BOARD_SIZE {
                        let mut unit = self.make_knight(knight, templates);
                        unit.queue_attacks(1, issued);
                        self.insert(self.len(), unit, pools);
                    }
                }
                AvengeEffect::Reborn => {
                    self.grant_bonus_keyword(index, Keyword::Reborn, templates, random);
                }
                AvengeEffect::TauntAndReborn => {
                    for kw in [Keyword::Taunt, Keyword::Reborn] {
                        self.grant_bonus_keyword(index, kw, templates, random);
                    }
                }
                AvengeEffect::BuffSelf { attack, health } => {
                    self.grant_stats(index, i32::from(attack), i32::from(health), templates);
                }
                AvengeEffect::BuffTribe {
                    tribe,
                    attack,
                    health,
                } => {
                    for pos in 0..self.len() {
                        if !self.slots[pos].is_dead() && self.slots[pos].is_tribe(tribe) {
                            self.grant_stats(pos, i32::from(attack), i32::from(health), templates);
                        }
                    }
                }
                AvengeEffect::BuffAdjacent { attack, health } => {
                    if index > 0 {
                        self.grant_stats(
                            index - 1,
                            i32::from(attack),
                            i32::from(health),
                            templates,
                        );
                    }
                    if index + 1 < self.len() {
                        self.grant_stats(
                            index + 1,
                            i32::from(attack),
                            i32::from(health),
                            templates,
                        );
                    }
                }
                AvengeEffect::ShareAttack { targets, repeats } => {
                    for _ in 0..repeats.get() {
                        self.share_attack(index, targets.get() as usize, templates, random);
                    }
                }
                AvengeEffect::DeathlyStriker { count } => {
                    let owner_serial = self.slots[index].serial;
                    let eligible = pools
                        .undead
                        .iter()
                        .filter(|unit| unit.tier() <= self.tier)
                        .count();
                    if eligible > 0 {
                        let eligible_u8 = eligible.min(u8::MAX as usize) as u8;
                        for _ in 0..count.get() {
                            if usize::from(self.hand_len) >= MAX_HAND_SIZE {
                                break;
                            }
                            let pick = usize::from(random.choose(eligible_u8));
                            if let Some(&template) = pools
                                .undead
                                .iter()
                                .filter(|unit| unit.tier() <= self.tier)
                                .nth(pick)
                            {
                                let mut unit = template;
                                unit.gain_undead_attack(self.undead_attack_bonus);
                                self.add_to_hand_owned(unit, owner_serial, pools);
                            }
                        }
                    }
                }
                AvengeEffect::PlayBloodGemsOnQuilboars { gems } => {
                    let all_allies = static_effects.bristlebach_portrait;
                    let gems = u32::from(gems.get());
                    for pos in 0..self.len() {
                        if !self.slots[pos].is_dead()
                            && (all_allies || self.slots[pos].is_tribe(Tribe::Quilboar))
                        {
                            self.play_blood_gem(pos, gems, templates, random, 0);
                        }
                    }
                }
                AvengeEffect::DamageHighestHealthEnemyByAttack => {
                    let dmg = self.slots[index].attack.max(0);
                    let source_serial = self.slots[index].serial;
                    if dmg > 0 {
                        let mut best_hp = i32::MIN;
                        let mut ties = [0_usize; MAX_BOARD_SIZE];
                        let mut tie_count = 0_usize;
                        for (pos, enemy) in opposing.slots[..opposing.len()].iter().enumerate() {
                            if enemy.is_dead() {
                                continue;
                            }
                            if enemy.health > best_hp {
                                best_hp = enemy.health;
                                ties[0] = pos;
                                tie_count = 1;
                            } else if enemy.health == best_hp {
                                ties[tie_count] = pos;
                                tie_count += 1;
                            }
                        }
                        if tie_count > 0 {
                            let target = ties[usize::from(random.choose(tie_count as u8))];
                            if opposing.receive_effect_damage(target, dmg, source_serial, pools) {
                                self.credit_effect_damage(index, dmg, pools);
                            }
                        }
                    }
                }
                AvengeEffect::BuffDeity { attack, health } => {
                    self.buff_deity_stats(attack, health, templates);
                }
                AvengeEffect::GainStartingCopy { count } => {
                    let start = pools.starting_boards[usize::from(self.side_index)];
                    if !start.is_empty() {
                        for _ in 0..count.get() {
                            let pick = random.choose_usize(start.len());
                            let copy = Self::clean_revivable_copy(start[pick]);
                            self.add_to_hand(copy, pools);
                        }
                    }
                }
                AvengeEffect::GainHandCards { count } => {
                    for _ in 0..count.get() {
                        self.trigger_non_minion_hand_add(templates);
                    }
                }
                AvengeEffect::GainRandomChromadrake { count } => {
                    self.gain_random_chromadrake(count.get(), pools, random);
                }
                AvengeEffect::ImproveBloodGemsAndGainCard { attack, health } => {
                    self.improve_blood_gems(attack, health);
                    self.trigger_non_minion_hand_add(templates);
                }
                AvengeEffect::CastGoldrinnBlessing { count } => {
                    for _ in 0..count.get() {
                        self.cast_combat_spell(CombatSpell::GoldrinnBlessing, pools, random, true);
                    }
                }
                AvengeEffect::TeammateGainCard | AvengeEffect::NoOp => {}
            }
        }
    }

    fn share_attack(
        &mut self,
        source: usize,
        targets: usize,
        templates: &[UnitTemplate],
        random: &mut TrialRandom,
    ) {
        let attack = self.slots[source].attack;
        let len = self.len();
        if targets >= len {
            for idx in 0..len {
                self.grant_stats(idx, attack, 0, templates);
            }
            return;
        }
        let mut candidates = std::array::from_fn::<_, MAX_BOARD_SIZE, _>(|index| index);
        let mut remaining = len;
        for _ in 0..targets {
            let choice = random.choose(remaining as u8) as usize;
            self.grant_stats(candidates[choice], attack, 0, templates);
            remaining -= 1;
            candidates[choice] = candidates[remaining];
        }
    }

    fn minion_damage(&self) -> i16 {
        self.slots[..self.len()]
            .iter()
            .map(|unit| i16::from(unit.tier()))
            .sum()
    }
}

pub struct Combat {
    boards: [Board; 2],
    cap: Option<u8>,
    spawns: Vec<Spawn>,
    templates: Vec<UnitTemplate>,
    granted_drs: Vec<GrantedDeathrattleKind>,
    static_effects: [StaticEffects; 2],
    teammate_minions: [Vec<Unit>; 2],
    undead_pool: Vec<Unit>,
    deathrattle_pool: Vec<Unit>,
    shop_pool: Vec<Unit>,
    undead_creation_pool: Vec<Unit>,
    golden_units: Vec<Unit>,
}

impl Combat {
    #[cfg(test)]
    pub fn from_scenario(scenario: &Scenario) -> Result<Self> {
        Self::from_scenario_with_mode(scenario, StartMode::PreCombat)
    }

    pub(super) fn from_scenario_with_mode(
        scenario: &Scenario,
        start_mode: StartMode,
    ) -> Result<Self> {
        validate(
            scenario.friendly.hero_health,
            scenario.opponent.hero_health,
            scenario.damage_cap,
        )?;
        let mut spawns = Vec::new();
        let mut templates = UnitTemplate::default_table();
        let granted_drs = default_granted_drs();
        let mut golden_units = Vec::new();
        let mut combat = Self {
            boards: [
                Board::from_warband_with_golden(
                    scenario.friendly.tavern_tier,
                    &scenario.friendly.minions,
                    scenario.friendly.blood_gem,
                    scenario.friendly.undead_attack_bonus,
                    scenario.friendly.beetle_bonus,
                    &mut spawns,
                    &mut templates,
                    &mut golden_units,
                )?,
                Board::from_warband_with_golden(
                    scenario.opponent.tavern_tier,
                    &scenario.opponent.minions,
                    scenario.opponent.blood_gem,
                    scenario.opponent.undead_attack_bonus,
                    scenario.opponent.beetle_bonus,
                    &mut spawns,
                    &mut templates,
                    &mut golden_units,
                )?,
            ],
            cap: scenario.damage_cap,
            spawns,
            templates,
            granted_drs,
            static_effects: [
                StaticEffects::from_combat_effects(&scenario.friendly.effects),
                StaticEffects::from_combat_effects(&scenario.opponent.effects),
            ],
            teammate_minions: [Vec::new(), Vec::new()],
            undead_pool: Vec::new(),
            deathrattle_pool: Vec::new(),
            shop_pool: Vec::new(),
            undead_creation_pool: Vec::new(),
            golden_units,
        };
        for (side_idx, warband) in [&scenario.friendly, &scenario.opponent].iter().enumerate() {
            let static_effects = &combat.static_effects[side_idx];
            let board = &mut combat.boards[side_idx];
            board.side_index = side_idx as u8;
            if let Some(deity) = warband.deity {
                ensure!(
                    deity.remaining <= deity.kind.awakening_threshold()
                        && deity.health >= 0
                        && deity.attack >= 0,
                    "Invalid Secret Deity"
                );
            }
            ensure!(
                warband
                    .effects
                    .tentacular
                    .is_none_or(|stats| stats.get() > 0),
                "Invalid Tentacular stats"
            );
            ensure!(
                warband.teammate_minions.len() <= MAX_BOARD_SIZE,
                "Invalid teammate warband size"
            );
            board.start_mode_is_snapshot = start_mode != StartMode::PreCombat;
            if usize::from(warband.attacked) < warband.minions.len() {
                board.next_attacker = warband.attacked;
            }
            board.set_deity(warband.deity);
            board.apply_combat_effects_init(&warband.effects);
            board.tasty_lobster_level =
                u16::try_from(warband.tasty_lobster_level).unwrap_or(u16::MAX);
            board.automaton_count = warband.automaton_count;
            board.spells_cast_this_game = warband.spells_cast_this_game;
            board.tavern_spells_cast_this_game = warband.tavern_spells_cast_this_game;
            board.sanlayn_scribe_deaths = warband.sanlayn_scribe_deaths;
            board.elementals_played = warband.elementals_played;
            board.discarded_this_game = warband.discarded_this_game;
            board.tavern_spell_bonus = warband.tavern_spell_bonus;
            board.volumizer_bonus = warband.volumizer_bonus;
            board.eternal_knight_bonus = warband.eternal_knight_bonus;
            board.beast_aura_attack = warband.beast_aura.0;
            board.beast_aura_health = warband.beast_aura.1;
            board.whelp_bonus = warband.whelp_bonus;
            for minion in &warband.saved_units {
                let mut unit = Unit::from_minion_compiled(
                    minion,
                    &mut combat.spawns,
                    &mut combat.templates,
                    &mut combat.golden_units,
                    &mut board.dr_overflow,
                    &mut board.dr_overflow_len,
                )?;
                if minion.reborn_attack.is_some() && unit.is_tribe(Tribe::Undead) {
                    unit.reborn_attack =
                        add_attack(unit.reborn_attack, warband.undead_attack_bonus);
                }
                board.apply_tribe_auras(&mut unit, static_effects, &combat.templates);
                board.save_unit(unit);
            }
            for &item in &warband.space_queue {
                board.push_space_summon(item);
            }
            for minion in &warband.teammate_minions {
                let mut unit = Unit::from_minion_compiled(
                    minion,
                    &mut combat.spawns,
                    &mut combat.templates,
                    &mut combat.golden_units,
                    &mut board.dr_overflow,
                    &mut board.dr_overflow_len,
                )?;
                if minion.reborn_attack.is_some() && unit.is_tribe(Tribe::Undead) {
                    unit.reborn_attack =
                        add_attack(unit.reborn_attack, warband.undead_attack_bonus);
                }
                board.apply_tribe_auras(&mut unit, static_effects, &combat.templates);
                combat.teammate_minions[side_idx].push(unit);
            }
            for i in 0..board.len() {
                let mut unit = board.slots[i];
                board.apply_tribe_auras(&mut unit, static_effects, &combat.templates);
                if start_mode == StartMode::PreCombat {
                    unit.apply_combat_aura(static_effects.combat_aura, &combat.templates);
                }
                board.slots[i] = unit;
            }
            for minion in warband.soul_fermenter_minions.iter().take(3) {
                let mut unit = Unit::from_minion_compiled(
                    minion,
                    &mut combat.spawns,
                    &mut combat.templates,
                    &mut combat.golden_units,
                    &mut board.dr_overflow,
                    &mut board.dr_overflow_len,
                )?;
                if minion.reborn_attack.is_some() && unit.is_tribe(Tribe::Undead) {
                    unit.reborn_attack =
                        add_attack(unit.reborn_attack, warband.undead_attack_bonus);
                }
                board.apply_tribe_auras(&mut unit, static_effects, &combat.templates);
                if let Some(pool_idx) = board.alloc_side_unit(unit) {
                    let slot = usize::from(board.resummon_len);
                    board.resummon_slots[slot] = pool_idx;
                    board.resummon_len += 1;
                }
            }
            for minion in warband.hand.iter().take(MAX_HAND_SIZE) {
                let mut unit = Unit::from_minion_compiled(
                    minion,
                    &mut combat.spawns,
                    &mut combat.templates,
                    &mut combat.golden_units,
                    &mut board.dr_overflow,
                    &mut board.dr_overflow_len,
                )?;
                if minion.reborn_attack.is_some() && unit.is_tribe(Tribe::Undead) {
                    unit.reborn_attack =
                        add_attack(unit.reborn_attack, warband.undead_attack_bonus);
                }
                board.apply_tribe_auras(&mut unit, static_effects, &combat.templates);
                let slot = usize::from(board.hand_len);
                board.hand[slot] = unit;
                board.hand_owners[slot] = 0;
                board.hand_len += 1;
            }
            for minion in warband.pre_dead_aberrations.iter().take(4) {
                let mut unit = Unit::from_minion_compiled(
                    minion,
                    &mut combat.spawns,
                    &mut combat.templates,
                    &mut combat.golden_units,
                    &mut board.dr_overflow,
                    &mut board.dr_overflow_len,
                )?;
                unit.health = unit.health.saturating_add(unit.damage).max(1);
                unit.damage = 0;
                board.apply_tribe_auras(&mut unit, static_effects, &combat.templates);
                if let Some(pool_idx) = board.alloc_side_unit(unit) {
                    let slot = usize::from(board.dead_aberration_count);
                    board.dead_aberration_slots[slot] = pool_idx;
                    board.dead_aberration_count += 1;
                }
            }
            if let Some(FragrantPhylactery::EnchantedSlot { slot, damage_taken }) =
                static_effects.fragrant_phylactery
            {
                let slot = usize::from(slot.get() - 1);
                ensure!(
                    slot < board.len() && damage_taken >= 0,
                    "Invalid Fragrant Phylactery carrier"
                );
                let carrier = &mut board.slots[slot];
                carrier.set_bit(ubits::FRAGRANT_PHYLACTERY, true);
                carrier.damage = damage_taken;
            }
            board.recompute_hooks(&combat.templates);
        }
        let needs_undead = combat.boards.iter().enumerate().any(|(side, board)| {
            board.slots[..board.len()]
                .iter()
                .chain(&board.side_pool[..usize::from(board.side_pool_len)])
                .chain(&board.hand[..usize::from(board.hand_len)])
                .chain(&combat.teammate_minions[side])
                .any(|unit| {
                    matches!(
                        unit.tpl(&combat.templates).avenge.map(|a| a.effect),
                        Some(AvengeEffect::DeathlyStriker { .. })
                    )
                })
        }) || combat.spawns.iter().any(|spawn| {
            matches!(
                spawn.friendly_effect,
                Some(FriendlyDeathrattle::SummonRandomUndead { .. })
            )
        });
        let needs_dr = combat.spawns.iter().any(|spawn| {
            matches!(
                spawn.friendly_effect,
                Some(FriendlyDeathrattle::SummonRandomDeathrattle { .. })
            )
        });
        let needs_shop = combat.boards.iter().enumerate().any(|(side, board)| {
            let se = &combat.static_effects[side];
            se.start_effects[..usize::from(se.start_effects_len)]
                .iter()
                .flatten()
                .any(|e| {
                    matches!(
                        e,
                        SideStartEffect::EmbraceYourRage | SideStartEffect::ShipInABottle
                    )
                })
                || se.side_avenges[..usize::from(se.side_avenge_len)]
                    .iter()
                    .flatten()
                    .any(|a| matches!(a.effect, SideAvengeEffect::GainRandomMagnetic))
                || board.secrets[..usize::from(board.secrets_len)]
                    .iter()
                    .flatten()
                    .any(|s| matches!(s, CombatSecret::Effigy))
                || board.slots[..board.len()]
                    .iter()
                    .chain(&board.side_pool[..usize::from(board.side_pool_len)])
                    .chain(&board.hand[..usize::from(board.hand_len)])
                    .any(|unit| {
                        let tpl = unit.tpl(&combat.templates);
                        let rally_shop = |r: Option<RallyEffect>| {
                            matches!(
                                r,
                                Some(
                                    RallyEffect::CastChefsChoiceOnRight { .. }
                                        | RallyEffect::GainRandomTier6 { .. }
                                        | RallyEffect::GainMostCommonTribe { .. }
                                )
                            )
                        };
                        rally_shop(tpl.rally)
                            || rally_shop(tpl.extra_rally)
                            || matches!(
                                tpl.battlecry_effect,
                                Some(BattlecryEffect::GainRandomTier6 { .. })
                            )
                    })
        }) || combat.spawns.iter().any(|spawn| {
            matches!(
                spawn.friendly_effect,
                Some(
                    FriendlyDeathrattle::SummonRandomBattlecryAndGet { .. }
                        | FriendlyDeathrattle::SummonRandomTribeAndGet { .. }
                        | FriendlyDeathrattle::GainRandomTier6 { .. }
                        | FriendlyDeathrattle::GainRandomElemental { .. }
                        | FriendlyDeathrattle::SummonRandomLegendary
                        | FriendlyDeathrattle::SummonLowerTier
                )
            )
        });
        let needs_undead_creations = combat.spawns.iter().any(|spawn| {
            matches!(
                spawn.friendly_effect,
                Some(FriendlyDeathrattle::SummonRandomUndeadCreationAndGet { .. })
            )
        });
        if needs_undead {
            combat.undead_pool = build_undead_pool(&mut combat.spawns, &mut combat.templates);
        }
        if needs_dr {
            combat.deathrattle_pool =
                build_deathrattle_pool(&mut combat.spawns, &mut combat.templates);
        }
        if needs_shop {
            combat.shop_pool = build_shop_pool(&mut combat.spawns, &mut combat.templates);
        }
        if needs_undead_creations {
            combat.undead_creation_pool =
                build_undead_creation_pool(&mut combat.spawns, &mut combat.templates);
        }
        register_scenario_granted_drs(
            &mut combat.granted_drs,
            &combat.templates,
            &combat.static_effects,
        );
        Ok(combat)
    }

    fn pools(&self) -> CombatPools<'_> {
        CombatPools {
            spawns: &self.spawns,
            templates: &self.templates,
            granted_drs: &self.granted_drs,
            static_effects: [&self.static_effects[0], &self.static_effects[1]],
            teammate_minions: [&self.teammate_minions[0], &self.teammate_minions[1]],
            starting_boards: [
                &self.boards[0].slots[..self.boards[0].len()],
                &self.boards[1].slots[..self.boards[1].len()],
            ],
            undead: &self.undead_pool,
            deathrattle: &self.deathrattle_pool,
            shop: &self.shop_pool,
            undead_creations: &self.undead_creation_pool,
            golden_units: &self.golden_units,
        }
    }

    pub(super) fn reordered_friendly_state(&self, order: &[usize]) -> FightState {
        let mut state = FightState {
            boards: self.boards,
        };
        let len = self.boards[0].len();
        debug_assert_eq!(order.len(), len);
        for (dst, &src) in order.iter().take(len).enumerate() {
            state.boards[0].slots[dst] = self.boards[0].slots[src];
        }
        state
    }

    pub(super) fn run_state(
        &self,
        initial: &FightState,
        random: &mut TrialRandom,
        first_attacker: Option<usize>,
    ) -> Option<i16> {
        let mut boards = initial.boards;
        let pools = self.pools();
        match fight(&mut boards, random, first_attacker, pools)? {
            FightResult::Winner(side) => {
                let board = &boards[side];
                Some(signed_damage(
                    i16::from(board.tier) + board.minion_damage(),
                    side,
                    self.cap,
                ))
            }
            FightResult::MutualElimination => Some(0),
            FightResult::Stalled => None,
        }
    }

    pub(super) fn run_state_detailed(
        &self,
        initial: &FightState,
        random: &mut TrialRandom,
        first_attacker: Option<usize>,
    ) -> (Option<i16>, bool, [bool; 2]) {
        let mut boards = initial.boards;
        let pools = self.pools();
        let mut friendly_first = boards[0].len >= boards[1].len;
        let dmg = match fight_impl::<false>(
            &mut boards,
            random,
            first_attacker,
            pools,
            None,
            Some(&mut friendly_first),
        ) {
            Some(FightResult::Winner(side)) => {
                let board = &boards[side];
                Some(signed_damage(
                    i16::from(board.tier) + board.minion_damage(),
                    side,
                    self.cap,
                ))
            }
            Some(FightResult::MutualElimination) => Some(0),
            Some(FightResult::Stalled) | None => None,
        };
        let deity_awakened = [
            boards[0].bbit(bbits::DEITY_EVER_AWAKENED),
            boards[1].bbit(bbits::DEITY_EVER_AWAKENED),
        ];
        (dmg, friendly_first, deity_awakened)
    }

    #[allow(dead_code)]
    pub fn run(&self, random: &mut TrialRandom, first_attacker: Option<usize>) -> Option<i16> {
        self.run_state(
            &FightState {
                boards: self.boards,
            },
            random,
            first_attacker,
        )
    }

    pub fn run_detailed(
        &self,
        random: &mut TrialRandom,
        first_attacker: Option<usize>,
    ) -> (Option<i16>, bool, [bool; 2]) {
        self.run_state_detailed(
            &FightState {
                boards: self.boards,
            },
            random,
            first_attacker,
        )
    }

    fn run_traced_impl(
        &self,
        random: &mut TrialRandom,
        first_attacker: Option<usize>,
        hero_health: [u16; 2],
        prevents_lethal: [bool; 2],
        names: [&[String]; 2],
    ) -> CombatTracer {
        let mut boards = self.boards;
        let pools = self.pools();
        let mut tracer = CombatTracer::new(&boards, pools.templates, names, hero_health);
        let result = fight_impl::<true>(
            &mut boards,
            random,
            first_attacker,
            pools,
            Some(FightObserver::Full(&mut tracer)),
            None,
        );
        tracer.finish(
            result,
            &boards,
            pools.templates,
            self.cap,
            hero_health,
            prevents_lethal,
        );
        tracer
    }

    pub(crate) fn run_traced(
        &self,
        random: &mut TrialRandom,
        first_attacker: Option<usize>,
        hero_health: [u16; 2],
        prevents_lethal: [bool; 2],
        names: [&[String]; 2],
    ) -> Vec<String> {
        self.run_traced_impl(random, first_attacker, hero_health, prevents_lethal, names)
            .lines
    }

    pub(crate) fn run_traced_steps(
        &self,
        random: &mut TrialRandom,
        first_attacker: Option<usize>,
        hero_health: [u16; 2],
        prevents_lethal: [bool; 2],
        names: [&[String]; 2],
    ) -> Vec<ReplayStep> {
        self.run_traced_impl(random, first_attacker, hero_health, prevents_lethal, names)
            .steps
    }

    pub(crate) fn run_with_swings(
        &self,
        random: &mut TrialRandom,
        first_attacker: Option<usize>,
    ) -> (Option<i16>, crate::swings::SwingTrial) {
        let mut boards = self.boards;
        let pools = self.pools();
        let mut init_serials = [[0_u16; MAX_BOARD_SIZE]; 2];
        let mut init_lens = [0_u8; 2];
        for (side, board) in boards.iter().enumerate() {
            let len = board.len().min(MAX_BOARD_SIZE);
            init_lens[side] = len as u8;
            for (slot_idx, unit) in board.slots[..len].iter().enumerate() {
                init_serials[side][slot_idx] = unit.serial;
            }
        }
        let mut swing = crate::swings::SwingTrial::new(init_serials, init_lens);
        let dmg = match fight_impl::<true>(
            &mut boards,
            random,
            first_attacker,
            pools,
            Some(FightObserver::Swings(&mut swing)),
            None,
        ) {
            Some(FightResult::Winner(side)) => {
                let board = &boards[side];
                Some(signed_damage(
                    i16::from(board.tier) + board.minion_damage(),
                    side,
                    self.cap,
                ))
            }
            Some(FightResult::MutualElimination) => Some(0),
            Some(FightResult::Stalled) | None => None,
        };
        (dmg, swing)
    }
}

pub struct DuoCombat {
    teams: [[Board; 2]; 2],
    cap: Option<u8>,
    spawns: Vec<Spawn>,
    templates: Vec<UnitTemplate>,
    granted_drs: Vec<GrantedDeathrattleKind>,
    static_effects: StaticEffects,
    undead_pool: Vec<Unit>,
    deathrattle_pool: Vec<Unit>,
    shop_pool: Vec<Unit>,
    undead_creation_pool: Vec<Unit>,
    golden_units: Vec<Unit>,
}

impl DuoCombat {
    pub fn from_scenario(scenario: &DuoScenario) -> Result<Self> {
        validate(
            scenario.friendly.effective_health,
            scenario.opponent.effective_health,
            scenario.damage_cap,
        )?;
        let mut teams = [[Board::default(); 2]; 2];
        let mut spawns = Vec::new();
        let mut templates = UnitTemplate::default_table();
        let mut granted_drs = default_granted_drs();
        let mut golden_units = Vec::new();
        for (team, input) in teams
            .iter_mut()
            .zip([&scenario.friendly, &scenario.opponent])
        {
            for (board, warband) in team.iter_mut().zip(&input.warbands) {
                *board = Board::from_warband_with_golden(
                    warband.tavern_tier,
                    &warband.minions,
                    warband.blood_gem,
                    warband.undead_attack_bonus,
                    (0, 0),
                    &mut spawns,
                    &mut templates,
                    &mut golden_units,
                )?;
                board.recompute_hooks(&templates);
            }
        }
        let needs_undead = teams.iter().flatten().any(|board| {
            board.slots[..board.len()].iter().any(|unit| {
                matches!(
                    unit.tpl(&templates).avenge.map(|a| a.effect),
                    Some(AvengeEffect::DeathlyStriker { .. })
                )
            })
        }) || spawns.iter().any(|spawn| {
            matches!(
                spawn.friendly_effect,
                Some(FriendlyDeathrattle::SummonRandomUndead { .. })
            )
        });
        let needs_dr = spawns.iter().any(|spawn| {
            matches!(
                spawn.friendly_effect,
                Some(FriendlyDeathrattle::SummonRandomDeathrattle { .. })
            )
        });
        let needs_shop = teams.iter().flatten().any(|board| {
            board.slots[..board.len()].iter().any(|unit| {
                let tpl = unit.tpl(&templates);
                let rally_shop = |r: Option<RallyEffect>| {
                    matches!(
                        r,
                        Some(
                            RallyEffect::CastChefsChoiceOnRight { .. }
                                | RallyEffect::GainRandomTier6 { .. }
                                | RallyEffect::GainMostCommonTribe { .. }
                        )
                    )
                };
                rally_shop(tpl.rally)
                    || rally_shop(tpl.extra_rally)
                    || matches!(
                        tpl.battlecry_effect,
                        Some(BattlecryEffect::GainRandomTier6 { .. })
                    )
            })
        }) || spawns.iter().any(|spawn| {
            matches!(
                spawn.friendly_effect,
                Some(
                    FriendlyDeathrattle::SummonRandomBattlecryAndGet { .. }
                        | FriendlyDeathrattle::SummonRandomTribeAndGet { .. }
                        | FriendlyDeathrattle::GainRandomTier6 { .. }
                        | FriendlyDeathrattle::GainRandomElemental { .. }
                        | FriendlyDeathrattle::SummonRandomLegendary
                        | FriendlyDeathrattle::SummonLowerTier
                )
            )
        });
        let needs_undead_creations = spawns.iter().any(|spawn| {
            matches!(
                spawn.friendly_effect,
                Some(FriendlyDeathrattle::SummonRandomUndeadCreationAndGet { .. })
            )
        });
        let undead_pool = if needs_undead {
            build_undead_pool(&mut spawns, &mut templates)
        } else {
            Vec::new()
        };
        let deathrattle_pool = if needs_dr {
            build_deathrattle_pool(&mut spawns, &mut templates)
        } else {
            Vec::new()
        };
        let shop_pool = if needs_shop {
            build_shop_pool(&mut spawns, &mut templates)
        } else {
            Vec::new()
        };
        let undead_creation_pool = if needs_undead_creations {
            build_undead_creation_pool(&mut spawns, &mut templates)
        } else {
            Vec::new()
        };
        let static_effects = StaticEffects::default();
        register_scenario_granted_drs(
            &mut granted_drs,
            &templates,
            std::slice::from_ref(&static_effects),
        );
        Ok(Self {
            teams,
            cap: scenario.damage_cap,
            spawns,
            templates,
            granted_drs,
            static_effects,
            undead_pool,
            deathrattle_pool,
            shop_pool,
            undead_creation_pool,
            golden_units,
        })
    }

    pub fn run(&self, random: &mut TrialRandom) -> Option<i16> {
        let mut teams = self.teams;
        let [left, right] = &mut teams;
        let mut front = [0, 0];
        let pools = CombatPools {
            spawns: &self.spawns,
            templates: &self.templates,
            granted_drs: &self.granted_drs,
            static_effects: [&self.static_effects, &self.static_effects],
            teammate_minions: [&[], &[]],
            starting_boards: [&[], &[]],
            undead: &self.undead_pool,
            deathrattle: &self.deathrattle_pool,
            shop: &self.shop_pool,
            undead_creations: &self.undead_creation_pool,
            golden_units: &self.golden_units,
        };
        loop {
            while front[0] < left.len() && left[front[0]].len == 0 {
                front[0] += 1;
            }
            while front[1] < right.len() && right[front[1]].len == 0 {
                front[1] += 1;
            }
            let (friendly, opponent) = match (left.get_mut(front[0]), right.get_mut(front[1])) {
                (Some(friendly), Some(opponent)) => (friendly, opponent),
                (Some(_), None) => return Some(team_damage(left, front[0], 0, self.cap)),
                (None, Some(_)) => return Some(team_damage(right, front[1], 1, self.cap)),
                (None, None) => return Some(0),
            };
            let mut pairing = [*friendly, *opponent];
            // Carry surviving units and consumed keywords over. Start a new attack order for each pairing.
            pairing[0].next_attacker = 0;
            pairing[1].next_attacker = 0;
            pairing[0].side_index = 0;
            pairing[1].side_index = 1;
            if matches!(
                fight(&mut pairing, random, None, pools)?,
                FightResult::Stalled
            ) {
                return None;
            }
            pairing[0].start_mode_is_snapshot = true;
            pairing[1].start_mode_is_snapshot = true;
            [*friendly, *opponent] = pairing;
        }
    }
}

fn validate(friendly_health: u16, opponent_health: u16, cap: Option<u8>) -> Result<()> {
    ensure!(
        friendly_health > 0 && opponent_health > 0,
        "Remaining health must be positive"
    );
    ensure!(cap.is_none_or(|cap| cap > 0), "Damage cap must be positive");
    Ok(())
}

fn team_damage(team: &[Board; 2], front: usize, side: usize, cap: Option<u8>) -> i16 {
    let damage =
        i16::from(team[front].tier) + team[front..].iter().map(Board::minion_damage).sum::<i16>();
    signed_damage(damage, side, cap)
}

fn signed_damage(damage: i16, side: usize, cap: Option<u8>) -> i16 {
    let damage = cap.map_or(damage, |cap| damage.min(i16::from(cap)));
    if side == 0 { damage } else { -damage }
}

enum FightResult {
    Winner(usize),
    MutualElimination,
    Stalled,
}

enum FightObserver<'a> {
    Full(&'a mut CombatTracer),
    Swings(&'a mut crate::swings::SwingTrial),
}

impl FightObserver<'_> {
    #[inline]
    fn reborrow(&mut self) -> FightObserver<'_> {
        match self {
            Self::Full(t) => FightObserver::Full(t),
            Self::Swings(s) => FightObserver::Swings(s),
        }
    }
}

struct CombatTracer {
    serial_names: Vec<((u8, u16), String)>,
    serial_origin: Vec<((u8, u16), usize)>,
    lines: Vec<String>,
    steps: Vec<ReplayStep>,
    hero_health: [u16; 2],
    step: usize,
}

impl CombatTracer {
    fn new(
        boards: &[Board; 2],
        templates: &[UnitTemplate],
        names: [&[String]; 2],
        hero_health: [u16; 2],
    ) -> Self {
        let mut serial_names = Vec::new();
        let mut serial_origin = Vec::new();
        for (side, board) in boards.iter().enumerate() {
            for (slot_idx, unit) in board.slots[..board.len()].iter().enumerate() {
                let label = names[side]
                    .get(slot_idx)
                    .filter(|s| !s.trim().is_empty())
                    .cloned()
                    .unwrap_or_else(|| {
                        let side_name = if side == 0 { "Friendly" } else { "Opponent" };
                        format!("{side_name} #{}", slot_idx + 1)
                    });
                serial_names.push(((board.side_index, unit.serial), label));
                serial_origin.push(((board.side_index, unit.serial), slot_idx));
            }
        }
        let mut tracer = Self {
            serial_names,
            serial_origin,
            lines: Vec::new(),
            steps: Vec::new(),
            hero_health,
            step: 0,
        };
        let mode_label = if boards[0].start_mode_is_snapshot {
            "First-Attack Snapshot"
        } else {
            "Pre-Combat"
        };
        tracer.lines.push(format!("Replay Mode: {mode_label}"));
        tracer.lines.push(format!(
            "Opening Friendly (T{}, {}): {}",
            boards[0].tier,
            boards[0].len(),
            tracer.format_board(&boards[0], templates)
        ));
        tracer.lines.push(format!(
            "Opening Opponent (T{}, {}): {}",
            boards[1].tier,
            boards[1].len(),
            tracer.format_board(&boards[1], templates)
        ));
        tracer.push_step(
            "Opening Boards",
            [&boards[0], &boards[1]],
            templates,
            None,
            None,
            None,
        );
        tracer
    }

    fn unit_origin(&self, side_index: u8, unit: &Unit) -> Option<usize> {
        self.serial_origin
            .iter()
            .find(|&&(key, _)| key == (side_index, unit.serial))
            .map(|&(_, slot)| slot)
    }

    fn unit_keywords(unit: &Unit, templates: &[UnitTemplate]) -> Vec<Keyword> {
        const ALL_KEYWORDS: [Keyword; 11] = [
            Keyword::Taunt,
            Keyword::DivineShield,
            Keyword::Reborn,
            Keyword::Venomous,
            Keyword::Poisonous,
            Keyword::Windfury,
            Keyword::Stealth,
            Keyword::Cleave,
            Keyword::TorethShield,
            Keyword::ImmuneWhileAttacking,
            Keyword::Resilient,
        ];
        ALL_KEYWORDS
            .into_iter()
            .filter(|&kw| unit.has(kw, templates))
            .collect()
    }

    fn snapshot_board(&self, board: &Board, templates: &[UnitTemplate]) -> Vec<ReplayUnit> {
        board.slots[..board.len()]
            .iter()
            .map(|unit| {
                let origin_slot = self.unit_origin(board.side_index, unit);
                ReplayUnit {
                    origin_slot,
                    name: self.unit_name(board.side_index, unit),
                    attack: unit.attack,
                    health: unit.health,
                    tier: unit.tier(),
                    golden: unit.bit(ubits::GOLDEN) || unit.tpl(templates).was_golden,
                    keywords: Self::unit_keywords(unit, templates),
                    is_summon: origin_slot.is_none(),
                    shield_hits: unit.shield_hits(),
                }
            })
            .collect()
    }

    #[allow(clippy::too_many_arguments)]
    fn push_step_with_hp(
        &mut self,
        label: impl Into<String>,
        boards: [&Board; 2],
        templates: &[UnitTemplate],
        active_attacker: Option<(u8, usize)>,
        active_defender: Option<(u8, usize)>,
        friendly_hp: u16,
        opponent_hp: u16,
        final_damage: Option<i16>,
    ) {
        let step_index = self.steps.len();
        let friendly = self.snapshot_board(boards[0], templates);
        let opponent = self.snapshot_board(boards[1], templates);
        self.steps.push(ReplayStep {
            step_index,
            label: label.into(),
            friendly,
            opponent,
            active_attacker,
            active_defender,
            friendly_hp,
            opponent_hp,
            final_damage,
        });
    }

    fn push_step(
        &mut self,
        label: impl Into<String>,
        boards: [&Board; 2],
        templates: &[UnitTemplate],
        active_attacker: Option<(u8, usize)>,
        active_defender: Option<(u8, usize)>,
        final_damage: Option<i16>,
    ) {
        self.push_step_with_hp(
            label,
            boards,
            templates,
            active_attacker,
            active_defender,
            self.hero_health[0],
            self.hero_health[1],
            final_damage,
        );
    }

    fn unit_name(&self, side_index: u8, unit: &Unit) -> String {
        if let Some((_, name)) = self
            .serial_names
            .iter()
            .find(|&&(key, _)| key == (side_index, unit.serial))
        {
            return name.clone();
        }
        if unit.tribes != 0 {
            format!("Token (T{})", unit.tier().max(1))
        } else {
            "Summon".to_string()
        }
    }

    fn format_unit(&self, side_index: u8, unit: &Unit, templates: &[UnitTemplate]) -> String {
        let mut tags = Vec::new();
        if unit.has(Keyword::Taunt, templates) {
            tags.push("Taunt");
        }
        if unit.has(Keyword::DivineShield, templates) {
            tags.push("DS");
        }
        if unit.has(Keyword::Windfury, templates) {
            tags.push("WF");
        }
        if unit.has(Keyword::Cleave, templates) {
            tags.push("Cleave");
        }
        if unit.has(Keyword::Reborn, templates) {
            tags.push("Reborn");
        }
        if unit.has(Keyword::Venomous, templates) {
            tags.push("Venom");
        }
        if unit.has(Keyword::Poisonous, templates) {
            tags.push("Poison");
        }
        if unit.has(Keyword::Stealth, templates) {
            tags.push("Stealth");
        }
        let name = self.unit_name(side_index, unit);
        if tags.is_empty() {
            format!("{name} ({}/{})", unit.attack, unit.health)
        } else {
            format!(
                "{name} ({}/{}, {})",
                unit.attack,
                unit.health,
                tags.join(", ")
            )
        }
    }

    fn format_board(&self, board: &Board, templates: &[UnitTemplate]) -> String {
        if board.len == 0 {
            return "<empty>".to_string();
        }
        board.slots[..board.len()]
            .iter()
            .map(|u| self.format_unit(board.side_index, u, templates))
            .collect::<Vec<_>>()
            .join(" | ")
    }

    fn side_tag(side_index: u8) -> &'static str {
        if side_index == 0 {
            "Friendly"
        } else {
            "Opponent"
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn finish(
        &mut self,
        result: Option<FightResult>,
        boards: &[Board; 2],
        templates: &[UnitTemplate],
        cap: Option<u8>,
        hero_health: [u16; 2],
        prevents_lethal: [bool; 2],
    ) {
        let (label, friendly_hp, opponent_hp, final_damage) = match result {
            Some(FightResult::Winner(side)) => {
                let board = &boards[side];
                let dmg = signed_damage(i16::from(board.tier) + board.minion_damage(), side, cap);
                if dmg > 0 {
                    let dealt = dmg as u16;
                    let lethal = !prevents_lethal[1] && dealt >= hero_health[1];
                    let rem = hero_health[1].saturating_sub(dealt);
                    let suffix = if lethal { " -> LETHAL!" } else { "" };
                    (
                        format!(
                            "Result: Friendly wins -> +{dmg} damage (Opponent HP {} -> {rem}){suffix}",
                            hero_health[1]
                        ),
                        hero_health[0],
                        rem,
                        Some(dmg),
                    )
                } else if dmg < 0 {
                    let taken = dmg.unsigned_abs();
                    let lethal = !prevents_lethal[0] && taken >= hero_health[0];
                    let rem = hero_health[0].saturating_sub(taken);
                    let suffix = if lethal { " -> LETHAL!" } else { "" };
                    (
                        format!(
                            "Result: Opponent wins -> {dmg} damage (Friendly HP {} -> {rem}){suffix}",
                            hero_health[0]
                        ),
                        rem,
                        hero_health[1],
                        Some(dmg),
                    )
                } else {
                    (
                        "Result: 0 damage".to_string(),
                        hero_health[0],
                        hero_health[1],
                        Some(0),
                    )
                }
            }
            Some(FightResult::MutualElimination) => (
                "Result: Tie (0 damage)".to_string(),
                hero_health[0],
                hero_health[1],
                Some(0),
            ),
            Some(FightResult::Stalled) | None => (
                "Result: Stalled (attack limit reached)".to_string(),
                hero_health[0],
                hero_health[1],
                None,
            ),
        };
        self.lines.push(label.clone());
        self.push_step_with_hp(
            label,
            [&boards[0], &boards[1]],
            templates,
            None,
            None,
            friendly_hp,
            opponent_hp,
            final_damage,
        );
    }
}

struct Reactions {
    issued: u16,
    remaining_strikes: u32,
}

impl Reactions {
    #[cfg(test)]
    #[inline(always)]
    fn strike(
        &mut self,
        boards: &mut [Board; 2],
        side: usize,
        attacker: usize,
        defender: usize,
        pools: CombatPools<'_>,
        random: &mut TrialRandom,
    ) -> Option<()> {
        self.strike_impl::<false>(boards, side, attacker, defender, pools, random, None)
    }

    #[allow(clippy::too_many_arguments)]
    fn strike_impl<const TRACE: bool>(
        &mut self,
        boards: &mut [Board; 2],
        side: usize,
        attacker: usize,
        defender: usize,
        pools: CombatPools<'_>,
        random: &mut TrialRandom,
        mut trace: Option<FightObserver<'_>>,
    ) -> Option<()> {
        let issued = self.issued;
        self.exchange_impl::<TRACE>(
            boards,
            side,
            attacker,
            defender,
            pools,
            random,
            trace.as_mut().map(FightObserver::reborrow),
            false,
        )?;
        if self.issued != issued {
            self.drain_impl::<TRACE>(boards, pools, random, trace)?;
        }
        Some(())
    }

    fn drain_impl<const TRACE: bool>(
        &mut self,
        boards: &mut [Board; 2],
        pools: CombatPools<'_>,
        random: &mut TrialRandom,
        mut trace: Option<FightObserver<'_>>,
    ) -> Option<()> {
        while let Some((side, index)) = Self::next_attack(boards) {
            let unit = &mut boards[side].slots[index];
            unit.pending_attacks -= 1;
            if unit.attack > 0
                && let Some(target) = boards[side ^ 1].choose_target(pools.templates, random)
            {
                self.exchange_impl::<TRACE>(
                    boards,
                    side,
                    index,
                    target,
                    pools,
                    random,
                    trace.as_mut().map(FightObserver::reborrow),
                    true,
                )?;
            }
        }
        Some(())
    }

    fn next_attack(boards: &[Board; 2]) -> Option<(usize, usize)> {
        boards
            .iter()
            .enumerate()
            .flat_map(|(side, board)| {
                board.slots[..board.len()]
                    .iter()
                    .enumerate()
                    .filter(|(_, unit)| unit.pending_attacks > 0)
                    .map(move |(index, unit)| (unit.reaction_order, side, index))
            })
            .min()
            .map(|(_, side, index)| (side, index))
    }

    #[allow(clippy::too_many_arguments)]
    fn exchange_impl<const TRACE: bool>(
        &mut self,
        boards: &mut [Board; 2],
        side: usize,
        attacker: usize,
        defender: usize,
        pools: CombatPools<'_>,
        random: &mut TrialRandom,
        trace: Option<FightObserver<'_>>,
        is_reaction: bool,
    ) -> Option<()> {
        self.remaining_strikes = self.remaining_strikes.checked_sub(1)?;
        let [left, right] = boards;
        let (attackers, defenders) = if side == 0 {
            (left, right)
        } else {
            (right, left)
        };
        attack_impl::<TRACE>(
            attackers,
            defenders,
            attacker,
            defender,
            pools,
            random,
            &mut self.issued,
            trace,
            is_reaction,
        );
        Some(())
    }
}

fn split_boards(boards: &mut [Board; 2], side: usize) -> (&mut Board, &mut Board) {
    let [left, right] = boards;
    if side == 0 {
        (left, right)
    } else {
        (right, left)
    }
}

fn select_fragrant_phylactery_carrier(
    board: &mut Board,
    pools: CombatPools<'_>,
    random: &mut TrialRandom,
) {
    if matches!(
        pools.static_effects[usize::from(board.side_index)].fragrant_phylactery,
        Some(FragrantPhylactery::LowestAttack)
    ) {
        let len = board.len();
        let units = &mut board.slots[..len];
        let lowest = units.iter().map(|unit| unit.attack).min().unwrap_or(0);
        let count = units.iter().filter(|unit| unit.attack == lowest).count();
        if count > 0 {
            let target = usize::from(random.choose(count as u8));
            if let Some(carrier) = units
                .iter_mut()
                .filter(|unit| unit.attack == lowest)
                .nth(target)
            {
                carrier.set_bit(ubits::FRAGRANT_PHYLACTERY, true);
            }
        }
    }
}

fn scaled_stat(base: u16, per_event: u16, count: u32) -> i32 {
    let scaled = u32::from(per_event)
        .saturating_mul(count)
        .saturating_add(u32::from(base));
    i32::try_from(scaled).unwrap_or(i32::MAX)
}

fn pick_pool_unit(
    pool: &[Unit],
    pred: impl Fn(&Unit) -> bool,
    random: &mut TrialRandom,
) -> Option<Unit> {
    let count = pool.iter().filter(|u| pred(u)).count();
    if count == 0 {
        return None;
    }
    let choice = random.choose_usize(count);
    pool.iter().filter(|u| pred(u)).nth(choice).copied()
}

fn execute_brukan_element(
    friendly: &mut Board,
    opposing: &mut Board,
    element: BrukanElement,
    pools: CombatPools<'_>,
    random: &mut TrialRandom,
    source_serial: u16,
) {
    let templates = pools.templates;
    match element {
        BrukanElement::Fire => {
            if let Some(first) = friendly.slots[..friendly.len()]
                .iter()
                .position(|u| !u.is_dead())
            {
                let atk = friendly.slots[first].attack.max(0);
                friendly.grant_stats(first, atk, 0, templates);
            }
        }
        BrukanElement::Earth => {
            let mut candidates = [0_usize; MAX_BOARD_SIZE];
            let mut count = 0;
            for (idx, unit) in friendly.slots[..friendly.len()].iter().enumerate() {
                if !unit.is_dead() {
                    candidates[count] = idx;
                    count += 1;
                }
            }
            let dr_id = find_granted_dr_id(
                pools.granted_drs,
                GrantedDeathrattleKind::FlourishingFrostling,
            );
            let picks = count.min(4);
            for pick in 0..picks {
                let choice = pick + usize::from(random.choose((count - pick) as u8));
                candidates.swap(pick, choice);
                let mut u = friendly.slots[candidates[pick]];
                friendly.push_unit_granted_dr(&mut u, dr_id);
                friendly.slots[candidates[pick]] = u;
            }
        }
        BrukanElement::Water => {
            if let Some(last) = friendly.slots[..friendly.len()]
                .iter()
                .rposition(|u| !u.is_dead())
            {
                for kw in [Keyword::Taunt, Keyword::DivineShield] {
                    friendly.grant_bonus_keyword(last, kw, templates, random);
                }
            }
        }
        BrukanElement::Lightning => {
            // "Start of Combat: Deal 1 damage to 5 random enemy minions."
            // Distinct random targets (sampling without replacement, like Earth Invocation).
            let mut candidates = [0_usize; MAX_BOARD_SIZE];
            let mut count = 0;
            for (idx, enemy) in opposing.slots[..opposing.len()].iter().enumerate() {
                if !enemy.is_dead() {
                    candidates[count] = idx;
                    count += 1;
                }
            }
            let picks = count.min(5);
            for pick in 0..picks {
                let choice = pick + usize::from(random.choose((count - pick) as u8));
                candidates.swap(pick, choice);
                opposing.receive_effect_damage(candidates[pick], 1, source_serial, pools);
            }
        }
    }
}

fn execute_side_start_effect(
    friendly: &mut Board,
    opposing: &mut Board,
    effect: SideStartEffect,
    pools: CombatPools<'_>,
    random: &mut TrialRandom,
    issued: &mut u16,
) {
    let templates = pools.templates;
    match effect {
        SideStartEffect::AllWillBurn { attack } => {
            let atk = i32::from(attack);
            for idx in 0..friendly.len() {
                if !friendly.slots[idx].is_dead() {
                    friendly.grant_stats(idx, atk, 0, templates);
                }
            }
            for idx in 0..opposing.len() {
                if !opposing.slots[idx].is_dead() {
                    opposing.grant_stats(idx, atk, 0, templates);
                }
            }
        }
        SideStartEffect::SwattingInsects => {
            if let Some(first) = friendly.slots[..friendly.len()]
                .iter()
                .position(|u| !u.is_dead())
            {
                for kw in [Keyword::Windfury, Keyword::Taunt, Keyword::DivineShield] {
                    friendly.grant_bonus_keyword(first, kw, templates, random);
                }
            }
        }
        SideStartEffect::WaxWarband { attack, health }
        | SideStartEffect::BuffDistinctTribes { attack, health } => {
            friendly.buff_random_per_distinct_tribe(
                i32::from(attack),
                i32::from(health),
                None,
                templates,
                random,
            );
        }
        SideStartEffect::EmbraceTheElements { element } => {
            execute_brukan_element(friendly, opposing, element, pools, random, 0);
            if element == BrukanElement::Lightning {
                friendly.resolve_damage_taken(pools, random);
                opposing.resolve_damage_taken(pools, random);
                friendly.resolve_shield_loss(pools, random);
                opposing.resolve_shield_loss(pools, random);
                settle_deaths(friendly, opposing, pools, random, issued);
            }
        }
        SideStartEffect::RapidReanimation { slot } => {
            let idx = usize::from(slot.get() - 1);
            if idx < friendly.len() && !friendly.slots[idx].is_dead() {
                let copy = Board::clean_revivable_copy(friendly.slots[idx]);
                if let Some(saved_idx) = friendly.save_unit(copy) {
                    friendly.push_space_summon(SpaceSummon::SavedExactCopy { saved_idx });
                    friendly.slots[idx].damage = friendly.slots[idx]
                        .damage
                        .saturating_add(friendly.slots[idx].health.max(0));
                    friendly.slots[idx].health = 0;
                    friendly.slots[idx].set_bit(ubits::LETHAL_HIT, true);
                    friendly.slots[idx].killed_by = 0;
                    settle_deaths(friendly, opposing, pools, random, issued);
                }
            }
        }
        SideStartEffect::EmbraceYourRage => {
            let picked = pick_pool_unit(pools.shop, |u| u.tier() == friendly.tier, random)
                .map(|u| friendly.prepare_pool_unit(u, templates))
                .or_else(|| {
                    friendly.slots[..friendly.len()]
                        .iter()
                        .filter(|u| !u.is_dead())
                        .max_by_key(|u| u.attack)
                        .copied()
                        .map(Board::clean_revivable_copy)
                });
            if let Some(unit) = picked {
                friendly.add_to_hand(unit, pools);
                friendly.insert(friendly.len(), unit, pools);
            }
        }
        SideStartEffect::GloriousGloop { slot, golden } => {
            let idx = usize::from(slot.get() - 1);
            transform_into_teammate_best(friendly, idx, golden, true, pools, random);
        }
        SideStartEffect::RighteousCharge => {
            if let Some(first) = friendly.slots[..friendly.len()]
                .iter()
                .position(|u| !u.is_dead())
            {
                friendly.grant_bonus_keyword(first, Keyword::DivineShield, templates, random);
                friendly.slots[first].queue_attacks(1, issued);
            }
        }
        SideStartEffect::EvilTwin => {
            if friendly.len() < MAX_BOARD_SIZE {
                let best_hp = friendly.slots[..friendly.len()]
                    .iter()
                    .filter(|u| !u.is_dead())
                    .map(|u| u.health)
                    .max();
                if let Some(best_hp) = best_hp
                    && let Some(pos) = friendly.slots[..friendly.len()]
                        .iter()
                        .position(|u| !u.is_dead() && u.health == best_hp)
                {
                    let copy = Board::clean_revivable_copy(friendly.slots[pos]);
                    friendly.insert((pos + 1).min(friendly.len()), copy, pools);
                }
            } else {
                friendly.push_space_summon(SpaceSummon::HighestStatCopy { by_health: true });
            }
        }
        SideStartEffect::StaffOfOrigination { attack, health } => {
            for idx in 0..friendly.len() {
                if !friendly.slots[idx].is_dead() {
                    friendly.grant_stats(idx, i32::from(attack), i32::from(health), templates);
                }
            }
        }
        SideStartEffect::StolenGold => {
            let left = friendly.slots[..friendly.len()]
                .iter()
                .position(|u| !u.is_dead());
            let right = friendly.slots[..friendly.len()]
                .iter()
                .rposition(|u| !u.is_dead());
            if let Some(l) = left {
                friendly.make_golden(l, pools);
            }
            if let Some(r) = right
                && Some(r) != left
            {
                friendly.make_golden(r, pools);
            }
        }
        SideStartEffect::BuffWarband { attack, health } => {
            for idx in 0..friendly.len() {
                if !friendly.slots[idx].is_dead() {
                    friendly.grant_stats(idx, i32::from(attack), i32::from(health), templates);
                }
            }
        }
        SideStartEffect::CopyLeftmost => {
            if friendly.len() < MAX_BOARD_SIZE
                && let Some(first) = friendly.slots[..friendly.len()]
                    .iter()
                    .position(|u| !u.is_dead())
            {
                let copy = Board::clean_revivable_copy(friendly.slots[first]);
                friendly.insert((first + 1).min(friendly.len()), copy, pools);
            }
        }
        SideStartEffect::MakeHighestTierTribeGolden { tribe } => {
            let best_tier = friendly.slots[..friendly.len()]
                .iter()
                .filter(|u| !u.is_dead() && !u.bit(ubits::GOLDEN) && u.is_tribe(tribe))
                .map(|u| u.tier())
                .max();
            if let Some(best_tier) = best_tier {
                let mut ties = [0_usize; MAX_BOARD_SIZE];
                let mut count = 0;
                for (idx, u) in friendly.slots[..friendly.len()].iter().enumerate() {
                    if !u.is_dead()
                        && !u.bit(ubits::GOLDEN)
                        && u.is_tribe(tribe)
                        && u.tier() == best_tier
                    {
                        ties[count] = idx;
                        count += 1;
                    }
                }
                if count > 0 {
                    let chosen = ties[usize::from(random.choose(count as u8))];
                    friendly.make_golden(chosen, pools);
                }
            }
        }
        SideStartEffect::DoubleLeftmostAttack => {
            if let Some(first) = friendly.slots[..friendly.len()]
                .iter()
                .position(|u| !u.is_dead())
            {
                let atk = friendly.slots[first].attack.max(0);
                friendly.grant_stats(first, atk, 0, templates);
            }
        }
        SideStartEffect::SetRandomEnemyHealthToOne => {
            let mut candidates = [0_usize; MAX_BOARD_SIZE];
            let mut count = 0;
            for (idx, enemy) in opposing.slots[..opposing.len()].iter().enumerate() {
                if !enemy.is_dead() {
                    candidates[count] = idx;
                    count += 1;
                }
            }
            if count > 0 {
                let target = candidates[usize::from(random.choose(count as u8))];
                opposing.slots[target].health = 1;
            }
        }
        SideStartEffect::LeftmostGainNearestEnemyStats => {
            if let Some(first) = friendly.slots[..friendly.len()]
                .iter()
                .position(|u| !u.is_dead())
            {
                let f_cnt = friendly.slots[..friendly.len()]
                    .iter()
                    .filter(|u| !u.is_dead())
                    .count() as isize;
                let mut e_alive = [0_usize; MAX_BOARD_SIZE];
                let mut e_cnt = 0_usize;
                for (idx, u) in opposing.slots[..opposing.len()].iter().enumerate() {
                    if !u.is_dead() {
                        e_alive[e_cnt] = idx;
                        e_cnt += 1;
                    }
                }
                if e_cnt > 0 {
                    let e_cnt_i = e_cnt as isize;
                    let dist = |j: usize| (2 * j as isize - e_cnt_i + f_cnt).abs();
                    let min_dist = (0..e_cnt).map(dist).min().unwrap();
                    let mut ties = [0_usize; MAX_BOARD_SIZE];
                    let mut tie_count = 0_usize;
                    for (j, &enemy_idx) in e_alive.iter().enumerate().take(e_cnt) {
                        if dist(j) == min_dist {
                            ties[tie_count] = enemy_idx;
                            tie_count += 1;
                        }
                    }
                    let chosen = ties[usize::from(random.choose(tie_count as u8))];
                    let enemy = opposing.slots[chosen];
                    friendly.grant_stats(
                        first,
                        enemy.attack.max(0),
                        enemy.health.max(0),
                        templates,
                    );
                }
            }
        }
        SideStartEffect::TriggerAllFriendlyDeathrattles => {
            trigger_snapshot_deathrattles(friendly, opposing, pools, random, issued, |_, unit| {
                unit.has_any_deathrattle()
            });
        }
        SideStartEffect::TriggerRylakDeathrattles => {
            trigger_snapshot_deathrattles(
                friendly,
                opposing,
                pools,
                random,
                issued,
                |board, unit| {
                    (0..usize::from(unit.dr_len()))
                        .filter_map(|i| board.unit_dr_at(unit, i))
                        .any(|slot| {
                            matches!(
                                pools.spawns[slot.get() - 1].friendly_effect,
                                Some(FriendlyDeathrattle::TriggerAdjacentBattlecry { .. })
                            )
                        })
                },
            );
        }
        SideStartEffect::SummonGoldenFish => {
            if friendly.len() < MAX_BOARD_SIZE {
                let mut fish = Unit {
                    attack: 4,
                    reborn_attack: 4,
                    health: 4,
                    tier_and_dr_len: 1,
                    template: TPL_GOLDEN_FISH,
                    tribes: Tribe::Beast.bit(),
                    ..Unit::default()
                };
                fish.set_bit(ubits::GOLDEN, true);
                friendly.insert(friendly.len(), fish, pools);
            }
        }
        SideStartEffect::SoulFermenter => {
            let to_remove = friendly.len().min(3);
            friendly.resummon_len = 0;
            for _ in 0..to_remove {
                let unit = friendly.slots[0];
                if let Some(pool_idx) = friendly.alloc_side_unit(Board::clean_revivable_copy(unit))
                {
                    let slot = usize::from(friendly.resummon_len);
                    friendly.resummon_slots[slot] = pool_idx;
                    friendly.resummon_len += 1;
                }
                let flen = friendly.len();
                friendly.slots.copy_within(1..flen, 0);
                friendly.len -= 1;
                if friendly.next_attacker > 0 {
                    friendly.next_attacker -= 1;
                }
            }
            friendly.recompute_hooks(templates);
            if friendly.next_attacker_idx() >= friendly.len() {
                friendly.next_attacker = 0;
            }
        }
        SideStartEffect::GiveEdgesKeyword { tribe, keyword } => {
            let matches = |u: &Unit| !u.is_dead() && tribe.is_none_or(|t| u.is_tribe(t));
            let left = friendly.slots[..friendly.len()].iter().position(matches);
            let right = friendly.slots[..friendly.len()].iter().rposition(matches);
            for pos in [left, right.filter(|r| Some(*r) != left)]
                .into_iter()
                .flatten()
            {
                friendly.grant_bonus_keyword(pos, keyword, templates, random);
            }
        }
        SideStartEffect::GiveLeftmostTribeShield { tribe, count } => {
            let mut given = 0_u8;
            for idx in 0..friendly.len() {
                if given >= count.get() {
                    break;
                }
                if !friendly.slots[idx].is_dead() && friendly.slots[idx].is_tribe(tribe) {
                    friendly.grant_bonus_keyword(idx, Keyword::DivineShield, templates, random);
                    given += 1;
                }
            }
        }
        SideStartEffect::GiveRandomTribeKeyword {
            tribe,
            keyword,
            count,
        } => {
            for pos in friendly.tribe_targets(tribe, None, usize::from(count.get()), random) {
                friendly.grant_bonus_keyword(pos, keyword, templates, random);
            }
        }
        SideStartEffect::GiveRallyMinionsShield => {
            for idx in 0..friendly.len() {
                if !friendly.slots[idx].is_dead()
                    && friendly.slots[idx].tpl(templates).rally.is_some()
                {
                    friendly.grant_bonus_keyword(idx, Keyword::DivineShield, templates, random);
                }
            }
        }
        SideStartEffect::SetHealthHalfAttack => {
            for idx in 0..friendly.len() {
                if !friendly.slots[idx].is_dead() {
                    let gain = friendly.slots[idx].attack.max(0) / 2;
                    friendly.grant_stats(idx, 0, gain, templates);
                }
            }
        }
        SideStartEffect::SetDragonsAttackToHighest => {
            let max_atk = friendly.slots[..friendly.len()]
                .iter()
                .filter(|u| !u.is_dead())
                .map(|u| u.attack)
                .max()
                .unwrap_or(0);
            for idx in 0..friendly.len() {
                if !friendly.slots[idx].is_dead()
                    && friendly.slots[idx].is_tribe(Tribe::Dragon)
                    && friendly.slots[idx].attack < max_atk
                {
                    let delta = max_atk.saturating_sub(friendly.slots[idx].attack);
                    friendly.grant_stats(idx, delta, 0, templates);
                }
            }
        }
        SideStartEffect::TripleNoTypeStats => {
            for idx in 0..friendly.len() {
                if !friendly.slots[idx].is_dead() && friendly.slots[idx].tribes == 0 {
                    let atk = friendly.slots[idx].attack.max(0).saturating_mul(2);
                    let hp = friendly.slots[idx].health.max(0).saturating_mul(2);
                    friendly.grant_stats(idx, atk, hp, templates);
                }
            }
        }
        SideStartEffect::DoubleEdgesTribeStats { tribe } => {
            let matches = |u: &Unit| !u.is_dead() && u.is_tribe(tribe);
            let left = friendly.slots[..friendly.len()].iter().position(matches);
            let right = friendly.slots[..friendly.len()].iter().rposition(matches);
            for pos in [left, right.filter(|r| Some(*r) != left)]
                .into_iter()
                .flatten()
            {
                let atk = friendly.slots[pos].attack.max(0);
                let hp = friendly.slots[pos].health.max(0);
                friendly.grant_stats(pos, atk, hp, templates);
            }
        }
        SideStartEffect::DoubleLowestAttackStats { count } => {
            let mut order = [0_usize; MAX_BOARD_SIZE];
            let mut len = 0;
            for (idx, u) in friendly.slots[..friendly.len()].iter().enumerate() {
                if !u.is_dead() {
                    order[len] = idx;
                    len += 1;
                }
            }
            order[..len].sort_by_key(|&idx| friendly.slots[idx].attack);
            for &pos in &order[..len.min(usize::from(count.get()))] {
                let atk = friendly.slots[pos].attack.max(0);
                let hp = friendly.slots[pos].health.max(0);
                friendly.grant_stats(pos, atk, hp, templates);
            }
        }
        SideStartEffect::DoubleRivendareHealth => {
            for idx in 0..friendly.len() {
                if !friendly.slots[idx].is_dead()
                    && friendly.slots[idx]
                        .tpl(templates)
                        .deathrattle_extra_triggers
                        > 0
                {
                    let hp = friendly.slots[idx].health.max(0);
                    friendly.grant_stats(idx, 0, hp, templates);
                }
            }
        }
        SideStartEffect::PlayBloodGemsAll { count } => {
            let gems = u32::from(count.get());
            for idx in 0..friendly.len() {
                if !friendly.slots[idx].is_dead() {
                    friendly.play_blood_gem(idx, gems, templates, random, 0);
                }
            }
        }
        SideStartEffect::BuffTribe {
            tribe,
            attack,
            health,
        } => {
            for idx in 0..friendly.len() {
                if !friendly.slots[idx].is_dead() && friendly.slots[idx].is_tribe(tribe) {
                    friendly.grant_stats(idx, i32::from(attack), i32::from(health), templates);
                }
            }
        }
        SideStartEffect::GrantDeathrattle { tribe, limit, kind } => {
            let mut candidates = [0_usize; MAX_BOARD_SIZE];
            let mut count = 0;
            for (idx, unit) in friendly.slots[..friendly.len()].iter().enumerate() {
                if !unit.is_dead() && tribe.is_none_or(|t| unit.is_tribe(t)) {
                    candidates[count] = idx;
                    count += 1;
                }
            }
            let dr_id = find_granted_dr_id(pools.granted_drs, kind);
            let picks = limit.map_or(count, |l| count.min(usize::from(l.get())));
            if limit.is_some() && picks < count {
                for pick in 0..picks {
                    let choice = pick + usize::from(random.choose((count - pick) as u8));
                    candidates.swap(pick, choice);
                }
            }
            for &pos in &candidates[..picks] {
                let mut u = friendly.slots[pos];
                friendly.push_unit_granted_dr(&mut u, dr_id);
                friendly.slots[pos] = u;
            }
        }
        SideStartEffect::BuffMurlocsWithHighestHandAttack => {
            let best_atk = friendly.hand[..usize::from(friendly.hand_len)]
                .iter()
                .map(|u| u.attack.max(0))
                .max()
                .unwrap_or(0);
            if best_atk > 0 {
                for idx in 0..friendly.len() {
                    if !friendly.slots[idx].is_dead() && friendly.slots[idx].is_tribe(Tribe::Murloc)
                    {
                        friendly.grant_stats(idx, best_atk, 0, templates);
                    }
                }
            }
        }
        SideStartEffect::LeftmostGainHighestHandStats => {
            let hand_len = usize::from(friendly.hand_len);
            if hand_len > 0
                && let Some(first) = friendly.slots[..friendly.len()]
                    .iter()
                    .position(|u| !u.is_dead())
                && let Some(best) = friendly.hand[..hand_len].iter().max_by_key(|u| u.health)
            {
                let (atk, hp) = (best.attack.max(0), best.health.max(0));
                friendly.grant_stats(first, atk, hp, templates);
            }
        }
        SideStartEffect::CrochetedSungill { attack, health } => {
            let hand_len = usize::from(friendly.hand_len);
            if hand_len > 0 {
                let best_hp = friendly.hand[..hand_len]
                    .iter()
                    .map(|u| u.health)
                    .max()
                    .unwrap();
                let mut ties = [0_usize; MAX_HAND_SIZE];
                let mut tie_count = 0;
                for (idx, u) in friendly.hand[..hand_len].iter().enumerate() {
                    if u.health == best_hp {
                        ties[tie_count] = idx;
                        tie_count += 1;
                    }
                }
                let chosen = ties[usize::from(random.choose(tie_count as u8))];
                friendly.grant_hand_stats(chosen, i32::from(attack), i32::from(health), templates);
                let unit = friendly.take_hand_for_summon(chosen);
                if let Some(saved_idx) = friendly.save_unit(unit) {
                    friendly.push_space_summon(SpaceSummon::SavedExactCopy { saved_idx });
                }
            }
        }
        SideStartEffect::QueueSpaceSummon { summon } => {
            friendly.push_space_summon(summon);
        }
        SideStartEffect::MagnetizeAllMechs { attack, health } => {
            for idx in 0..friendly.len() {
                if !friendly.slots[idx].is_dead() && friendly.slots[idx].is_tribe(Tribe::Mech) {
                    friendly.grant_stats(idx, attack, health, templates);
                }
            }
        }
        SideStartEffect::ShipInABottle => {
            let pirate = pick_pool_unit(pools.shop, |u| u.is_tribe(Tribe::Pirate), random)
                .map(|u| friendly.prepare_pool_unit(u, templates))
                .unwrap_or_else(|| Unit {
                    attack: 3,
                    reborn_attack: 3,
                    health: 3,
                    tier_and_dr_len: 2,
                    tribes: Tribe::Pirate.bit(),
                    ..Unit::default()
                });
            friendly.add_to_hand(pirate, pools);
            let mut attacking_pirate = pirate;
            attacking_pirate.queue_attacks(1, issued);
            friendly.insert(friendly.len(), attacking_pirate, pools);
        }
        SideStartEffect::SummonTeammateHighestHealth => {
            let teammates = pools.teammate_minions[usize::from(friendly.side_index)];
            if !teammates.is_empty() && friendly.len() < MAX_BOARD_SIZE {
                let best_hp = teammates.iter().map(|u| u.health).max().unwrap();
                let mut ties = [0_usize; MAX_BOARD_SIZE];
                let mut tie_count = 0;
                for (idx, u) in teammates.iter().enumerate() {
                    if u.health == best_hp {
                        ties[tie_count] = idx;
                        tie_count += 1;
                    }
                }
                let chosen = ties[usize::from(random.choose(tie_count as u8))];
                let copy = Board::clean_revivable_copy(teammates[chosen]);
                friendly.insert(friendly.len(), copy, pools);
            }
        }
        SideStartEffect::GiveFacelessConvertersReborn => {
            let board_len = friendly.len();
            for pos in 0..board_len {
                let unit = friendly.slots[pos];
                if !unit.is_dead() {
                    let is_converter = (0..usize::from(unit.dr_len()))
                        .filter_map(|i| friendly.unit_dr_at(&unit, i))
                        .any(|slot| {
                            matches!(
                                pools.spawns[slot.get() - 1].friendly_effect,
                                Some(FriendlyDeathrattle::FacelessConverter { .. })
                            )
                        });
                    if is_converter {
                        friendly.slots[pos].add_flag_bits(Keyword::Reborn.bit());
                        friendly.slots[pos].add_initial_flag_bits(Keyword::Reborn.bit());
                    }
                }
            }
        }
        SideStartEffect::GiveEternalKnightsTauntAndReborn => {
            let flen = friendly.len();
            for unit in &mut friendly.slots[..flen] {
                if !unit.is_dead() && unit.tpl(templates).eternal_knight.is_some() {
                    unit.add_flag_bits(Keyword::Taunt.bit() | Keyword::Reborn.bit());
                    unit.add_initial_flag_bits(Keyword::Taunt.bit() | Keyword::Reborn.bit());
                }
            }
        }
    }
}

fn register_scenario_granted_drs(
    table: &mut Vec<GrantedDeathrattleKind>,
    templates: &[UnitTemplate],
    static_effects: &[StaticEffects],
) {
    for tpl in templates {
        if let Some(StartOfCombatRule::GrantDeathrattle { kind, .. }) = tpl.start_of_combat_rule {
            register_granted_dr(table, kind);
        }
    }
    for se in static_effects {
        for eff in se.start_effects[..usize::from(se.start_effects_len)]
            .iter()
            .flatten()
        {
            if let SideStartEffect::GrantDeathrattle { kind, .. } = *eff {
                register_granted_dr(table, kind);
            }
        }
    }
}

fn transform_into_teammate_best(
    board: &mut Board,
    slot: usize,
    golden: bool,
    by_tier: bool,
    pools: CombatPools<'_>,
    random: &mut TrialRandom,
) {
    let teammates = pools.teammate_minions[usize::from(board.side_index)];
    if slot >= board.len() || teammates.is_empty() || board.slots[slot].is_dead() {
        return;
    }
    let key = |u: &Unit| {
        if by_tier {
            i32::from(u.tier())
        } else {
            u.health
        }
    };
    let best = teammates.iter().map(key).max().unwrap();
    let mut ties = [0_usize; MAX_BOARD_SIZE];
    let mut tie_count = 0;
    for (idx, u) in teammates.iter().enumerate() {
        if key(u) == best {
            ties[tie_count] = idx;
            tie_count += 1;
        }
    }
    let chosen = ties[usize::from(random.choose(tie_count as u8))];
    let mut copy = Board::clean_revivable_copy(teammates[chosen]);
    copy.serial = board.slots[slot].serial;
    board.slots[slot] = copy;
    board.recompute_hooks(pools.templates);
    if golden {
        board.make_golden(slot, pools);
    }
}

fn execute_unit_soc_rule(
    friendly: &mut Board,
    opposing: &mut Board,
    index: usize,
    rule: StartOfCombatRule,
    pools: CombatPools<'_>,
    random: &mut TrialRandom,
    issued: &mut u16,
) {
    let templates = pools.templates;
    match rule {
        StartOfCombatRule::MantidQueen { rolls_per_tribe } => {
            let rolls = friendly.distinct_tribe_count() * usize::from(rolls_per_tribe.get());
            for _ in 0..rolls {
                friendly.grant_stats(index, 5, 5, templates);
                let unit = friendly.slots[index];
                let keywords = crate::SEASON_15_BONUS_KEYWORDS;
                let count = keywords
                    .iter()
                    .filter(|&&kw| !unit.has(kw, templates))
                    .count();
                if count > 0 {
                    let choice = usize::from(random.choose(count as u8));
                    if let Some(keyword) = keywords
                        .into_iter()
                        .filter(|&kw| !unit.has(kw, templates))
                        .nth(choice)
                    {
                        friendly.grant_bonus_keyword(index, keyword, templates, random);
                    }
                }
            }
        }
        StartOfCombatRule::AdjacentMultiHitShields { extra_hits } => {
            for pos in [
                index.checked_sub(1),
                (index + 1 < friendly.len()).then_some(index + 1),
            ]
            .into_iter()
            .flatten()
            {
                let target = &mut friendly.slots[pos];
                if !target.is_dead() {
                    if target.has(Keyword::DivineShield, templates) {
                        target.set_shield_hits(
                            target.shield_hits().max(1).saturating_add(extra_hits.get()),
                        );
                    } else {
                        friendly.grant_bonus_keyword(pos, Keyword::DivineShield, templates, random);
                    }
                }
            }
        }
        StartOfCombatRule::BuffTribe {
            tribe,
            attack,
            health,
            other_only,
        } => {
            for pos in 0..friendly.len() {
                if !friendly.slots[pos].is_dead()
                    && (!other_only || pos != index)
                    && friendly.slots[pos].is_tribe(tribe)
                {
                    friendly.grant_stats(pos, i32::from(attack), i32::from(health), templates);
                }
            }
        }
        StartOfCombatRule::BuffNeighborsHealthFromAttack { both_neighbors } => {
            if index > 0 && !friendly.slots[index - 1].is_dead() {
                let atk = friendly.slots[index - 1].attack.max(0);
                friendly.grant_stats(index - 1, 0, atk, templates);
            }
            if both_neighbors && index + 1 < friendly.len() && !friendly.slots[index + 1].is_dead()
            {
                let atk = friendly.slots[index + 1].attack.max(0);
                friendly.grant_stats(index + 1, 0, atk, templates);
            }
        }
        StartOfCombatRule::BuffSelfIfFourTribes { multiplier } => {
            if friendly.distinct_tribe_count() >= 4 {
                let best_atk = friendly.slots[..friendly.len()]
                    .iter()
                    .filter(|u| !u.is_dead())
                    .map(|u| u.attack.max(0))
                    .max()
                    .unwrap_or(0);
                let best_hp = friendly.slots[..friendly.len()]
                    .iter()
                    .filter(|u| !u.is_dead())
                    .map(|u| u.health.max(0))
                    .max()
                    .unwrap_or(0);
                let mult = i32::from(multiplier.get());
                friendly.grant_stats(
                    index,
                    best_atk.saturating_mul(mult),
                    best_hp.saturating_mul(mult),
                    templates,
                );
            }
        }
        StartOfCombatRule::BeastCombatAttackAura { attack } => {
            // Patch 37.2.2: Humming Bird buffs all friendly minions in Season 15.
            if pools.static_effects[usize::from(friendly.side_index)].season_15 {
                friendly.minion_aura_attack = friendly
                    .minion_aura_attack
                    .saturating_add(i32::from(attack));
                for pos in 0..friendly.len() {
                    if !friendly.slots[pos].is_dead() {
                        friendly.grant_stats(pos, i32::from(attack), 0, templates);
                    }
                }
            } else {
                friendly.beast_aura_attack =
                    friendly.beast_aura_attack.saturating_add(i32::from(attack));
                for pos in 0..friendly.len() {
                    if !friendly.slots[pos].is_dead() && friendly.slots[pos].is_tribe(Tribe::Beast)
                    {
                        friendly.grant_stats(pos, i32::from(attack), 0, templates);
                    }
                }
            }
        }
        StartOfCombatRule::GainDeityStats { multiplier } => {
            let (atk, hp) = if !friendly.bbit(bbits::DEITY_AWAKENED) && friendly.deity_packed != 0 {
                (friendly.deity_attack.max(0), friendly.deity_health.max(0))
            } else if let Some(unit) = friendly.slots[..friendly.len()]
                .iter()
                .find(|u| !u.is_dead() && u.deity().is_some())
            {
                (unit.attack.max(0), unit.health.max(0))
            } else {
                (0, 0)
            };
            let mult = i32::from(multiplier.get());
            friendly.grant_stats(
                index,
                atk.saturating_mul(mult),
                hp.saturating_mul(mult),
                templates,
            );
        }
        StartOfCombatRule::BuffRandomTribeAndShield {
            tribe,
            attack,
            health,
            count,
            other_only,
        } => {
            let exclude = other_only.then_some(index);
            for pos in friendly.tribe_targets(tribe, exclude, usize::from(count.get()), random) {
                friendly.grant_bonus_keyword(pos, Keyword::DivineShield, templates, random);
                friendly.grant_stats(pos, i32::from(attack), i32::from(health), templates);
            }
        }
        StartOfCombatRule::CastShinyRing { count } => {
            for _ in 0..count.get() {
                friendly.cast_combat_spell(CombatSpell::ShinyRing, pools, random, true);
            }
        }
        StartOfCombatRule::GainHighestHandAttack { multiplier } => {
            let best_atk = friendly.hand[..usize::from(friendly.hand_len)]
                .iter()
                .map(|u| u.attack.max(0))
                .max()
                .unwrap_or(0);
            let gain = best_atk.saturating_mul(i32::from(multiplier.get()));
            friendly.grant_stats(index, gain, 0, templates);
        }
        StartOfCombatRule::GainAllHandStats { multiplier } => {
            let mult = i32::from(multiplier.get());
            let mut sum_atk = 0_i32;
            let mut sum_hp = 0_i32;
            for u in &friendly.hand[..usize::from(friendly.hand_len)] {
                sum_atk = sum_atk.saturating_add(u.attack.max(0));
                sum_hp = sum_hp.saturating_add(u.health.max(0));
            }
            friendly.grant_stats(
                index,
                sum_atk.saturating_mul(mult),
                sum_hp.saturating_mul(mult),
                templates,
            );
        }
        StartOfCombatRule::PrototypeBuilder => {
            let builder_serial = friendly.slots[index].serial;
            if !friendly.space_queue.iter().any(|item| {
                matches!(item, Some(SpaceSummon::PrototypeAutomaton { builder_serial: serial }) if *serial == builder_serial)
            }) {
                friendly.push_space_summon(SpaceSummon::PrototypeAutomaton { builder_serial });
            }
        }
        StartOfCombatRule::DiremuckSummon { count } => {
            for _ in 0..count.get() {
                friendly.push_space_summon(SpaceSummon::DiremuckMurloc);
            }
        }
        StartOfCombatRule::DestroyAndSaveForDeathrattle { both_neighbors } => {
            let mut targets = [None; 2];
            if index > 0 && !friendly.slots[index - 1].is_dead() {
                targets[0] = Some(index - 1);
            }
            if both_neighbors && index + 1 < friendly.len() && !friendly.slots[index + 1].is_dead()
            {
                targets[1] = Some(index + 1);
            }
            let salvager_serial = friendly.slots[index].serial;
            for target_idx in targets.into_iter().flatten() {
                let target = friendly.slots[target_idx];
                if target.tpl(templates).cannot_be_salvaged {
                    continue;
                }
                let copy = Board::clean_revivable_copy(target);
                if let Some(saved_idx) = friendly.save_unit(copy) {
                    let s_len = usize::from(friendly.slots[index].salvage_len());
                    if s_len < friendly.slots[index].salvage_slots.len() {
                        friendly.slots[index].salvage_slots[s_len] = saved_idx;
                        friendly.slots[index].set_salvage_len((s_len + 1) as u8);
                    }
                }
                friendly.slots[target_idx].damage = friendly.slots[target_idx]
                    .damage
                    .saturating_add(friendly.slots[target_idx].health.max(0));
                friendly.slots[target_idx].health = 0;
                friendly.slots[target_idx].set_bit(ubits::LETHAL_HIT, true);
                friendly.slots[target_idx].killed_by = salvager_serial;
            }
            settle_deaths(friendly, opposing, pools, random, issued);
        }
        StartOfCombatRule::CopyLeftmostDeathrattles {
            count,
            copies_per_dr,
        } => {
            let mut copied_sources = 0_u8;
            for pos in 0..friendly.len() {
                if copied_sources >= count.get() {
                    break;
                }
                if pos == index || friendly.slots[pos].is_dead() {
                    continue;
                }
                if matches!(
                    friendly.slots[pos].tpl(templates).start_of_combat_rule,
                    Some(StartOfCombatRule::CopyLeftmostDeathrattles { .. })
                ) {
                    continue;
                }
                let src = friendly.slots[pos];
                let dr_cnt = usize::from(src.dr_len());
                let gd_cnt = usize::from(src.granted_dr_len());
                if dr_cnt == 0
                    && gd_cnt == 0
                    && src.leapfrogger_normal == 0
                    && src.leapfrogger_golden == 0
                {
                    continue;
                }
                copied_sources += 1;
                let mut dr_ids = [0_u16; MAX_UNIT_DEATHRATTLES];
                for (i, slot) in dr_ids.iter_mut().enumerate().take(dr_cnt) {
                    *slot = friendly.unit_dr_at(&src, i).map_or(0, |n| n.get() as u16);
                }
                let mut gd_ids = [0_u8; 6];
                for (i, slot) in gd_ids.iter_mut().enumerate().take(gd_cnt) {
                    *slot = friendly.unit_granted_dr_at(&src, i);
                }
                let mut dst = friendly.slots[index];
                for _ in 0..copies_per_dr.get() {
                    for &dr_id in &dr_ids[..dr_cnt] {
                        if dr_id != 0 {
                            friendly.push_unit_dr(&mut dst, dr_id);
                        }
                    }
                    for &gd_id in &gd_ids[..gd_cnt] {
                        if gd_id != 0 {
                            friendly.push_unit_granted_dr(&mut dst, gd_id);
                        }
                    }
                    dst.leapfrogger_normal = dst
                        .leapfrogger_normal
                        .saturating_add(src.leapfrogger_normal);
                    dst.leapfrogger_golden = dst
                        .leapfrogger_golden
                        .saturating_add(src.leapfrogger_golden);
                }
                friendly.slots[index] = dst;
            }
        }
        StartOfCombatRule::TransformIntoTeammateHighestHealth { golden } => {
            transform_into_teammate_best(friendly, index, golden, false, pools, random);
        }
        StartOfCombatRule::TransformIntoLeftMinion { golden } => {
            if index > 0 && !friendly.slots[index - 1].is_dead() {
                let mut copy = friendly.slots[index - 1];
                copy.serial = friendly.slots[index].serial;
                copy.killed_by = 0;
                copy.deaths_since_avenge = 0;
                copy.pending_attacks = 0;
                friendly.slots[index] = copy;
                friendly.recompute_hooks(pools.templates);
                if golden {
                    friendly.make_golden(index, pools);
                }
            }
        }
        StartOfCombatRule::GrantUndeadFullReborn { both_neighbors } => {
            let mut apply_to = |pos: usize| {
                if pos < friendly.len()
                    && !friendly.slots[pos].is_dead()
                    && friendly.slots[pos].is_tribe(Tribe::Undead)
                {
                    let u = &mut friendly.slots[pos];
                    u.add_flag_bits(Keyword::Reborn.bit());
                    u.set_reborn_full_enchant(true);
                }
            };
            apply_to(index + 1);
            if both_neighbors && index > 0 {
                apply_to(index - 1);
            }
        }
        StartOfCombatRule::GrantDeathrattle {
            tribe,
            other_only,
            kind,
        } => {
            let dr_id = find_granted_dr_id(pools.granted_drs, kind);
            for pos in 0..friendly.len() {
                if friendly.slots[pos].is_dead() || (other_only && pos == index) {
                    continue;
                }
                if tribe.is_none_or(|t| friendly.slots[pos].is_tribe(t)) {
                    let mut u = friendly.slots[pos];
                    friendly.push_unit_granted_dr(&mut u, dr_id);
                    friendly.slots[pos] = u;
                }
            }
        }
        StartOfCombatRule::TriggerOwnDeathrattles => {
            if friendly.slots[index].has_any_deathrattle() {
                let dr_repeats = friendly.deathrattle_repeats(
                    pools.static_effects[usize::from(friendly.side_index)],
                    templates,
                );
                let unit = friendly.slots[index];
                let empty_wave = DeathWave::default();
                friendly.trigger_unit_deathrattles(
                    unit,
                    (index + 1).min(friendly.len()),
                    opposing,
                    &empty_wave,
                    pools,
                    dr_repeats,
                    random,
                    issued,
                );
                settle_deaths(friendly, opposing, pools, random, issued);
            }
        }
        StartOfCombatRule::GainLeftNeighborAttack => {
            if index > 0 && !friendly.slots[index - 1].is_dead() {
                let atk = friendly.slots[index - 1].attack.max(0);
                friendly.grant_stats(index, atk, 0, templates);
            }
        }
        StartOfCombatRule::SummonExactCopy => {
            if friendly.len() < MAX_BOARD_SIZE {
                let mut copy = friendly.slots[index];
                copy.serial = 0;
                copy.damage = 0;
                copy.killed_by = 0;
                copy.pending_attacks = 0;
                copy.reaction_order = 0;
                copy.set_bit(ubits::KILLED_BY_ATTACK, false);
                copy.set_bit(ubits::SOC_CONSUMED, true);
                friendly.insert((index + 1).min(friendly.len()), copy, pools);
            }
        }
        StartOfCombatRule::MultiplyOwnStats {
            attack_mult,
            health_mult,
        } => {
            let unit = friendly.slots[index];
            let atk_gain = unit
                .attack
                .max(0)
                .saturating_mul(i32::from(attack_mult.get() - 1));
            let hp_gain = unit
                .health
                .max(0)
                .saturating_mul(i32::from(health_mult.get() - 1));
            friendly.grant_stats(index, atk_gain, hp_gain, templates);
        }
        StartOfCombatRule::BuffSelfAndNeighborsByTier { multiplier } => {
            let gain = i32::from(friendly.tier).saturating_mul(i32::from(multiplier.get()));
            let len = friendly.len();
            if index > 0 && !friendly.slots[index - 1].is_dead() {
                friendly.grant_stats(index - 1, gain, gain, templates);
            }
            if !friendly.slots[index].is_dead() {
                friendly.grant_stats(index, gain, gain, templates);
            }
            if index + 1 < len && !friendly.slots[index + 1].is_dead() {
                friendly.grant_stats(index + 1, gain, gain, templates);
            }
        }
        StartOfCombatRule::GainAdjacentStats { multiplier } => {
            let mult = i32::from(multiplier.get());
            let mut atk = 0_i32;
            let mut hp = 0_i32;
            if index > 0 && !friendly.slots[index - 1].is_dead() {
                atk = atk.saturating_add(friendly.slots[index - 1].attack.max(0));
                hp = hp.saturating_add(friendly.slots[index - 1].health.max(0));
            }
            if index + 1 < friendly.len() && !friendly.slots[index + 1].is_dead() {
                atk = atk.saturating_add(friendly.slots[index + 1].attack.max(0));
                hp = hp.saturating_add(friendly.slots[index + 1].health.max(0));
            }
            friendly.grant_stats(
                index,
                atk.saturating_mul(mult),
                hp.saturating_mul(mult),
                templates,
            );
        }
        StartOfCombatRule::DamageHighestHealthEnemyByAttack { multiplier } => {
            let dmg = friendly.slots[index]
                .attack
                .max(0)
                .saturating_mul(i32::from(multiplier.get()));
            let source_serial = friendly.slots[index].serial;
            if dmg > 0 {
                let mut best_hp = i32::MIN;
                let mut ties = [0_usize; MAX_BOARD_SIZE];
                let mut tie_count = 0_usize;
                for (pos, enemy) in opposing.slots[..opposing.len()].iter().enumerate() {
                    if enemy.is_dead() {
                        continue;
                    }
                    if enemy.health > best_hp {
                        best_hp = enemy.health;
                        ties[0] = pos;
                        tie_count = 1;
                    } else if enemy.health == best_hp {
                        ties[tie_count] = pos;
                        tie_count += 1;
                    }
                }
                if tie_count > 0 {
                    let target = ties[usize::from(random.choose(tie_count as u8))];
                    if opposing.receive_effect_damage(target, dmg, source_serial, pools) {
                        friendly.credit_effect_damage(index, dmg, pools);
                    }
                    settle_deaths(friendly, opposing, pools, random, issued);
                }
            }
        }
        StartOfCombatRule::BuffSelf { attack, health } => {
            if attack > 0 || health > 0 {
                friendly.grant_stats(index, i32::from(attack), i32::from(health), templates);
            }
        }
        StartOfCombatRule::TriggerAllFriendlyDeathrattles { repeats } => {
            for _ in 0..repeats.get() {
                trigger_snapshot_deathrattles(friendly, opposing, pools, random, issued, |_, u| {
                    u.has_any_deathrattle()
                });
            }
        }
        StartOfCombatRule::GainDistinctTribeStats { count, multiplier } => {
            let (mut targets, total) = friendly.distinct_tribe_targets(Some(index), random);
            let picks = total.min(usize::from(count.get()));
            let mult = i32::from(multiplier.get());
            let mut atk = 0_i32;
            let mut hp = 0_i32;
            for pick in 0..picks {
                let choice = pick + usize::from(random.choose((total - pick) as u8));
                targets.swap(pick, choice);
                let pos = targets[pick];
                atk = atk.saturating_add(friendly.slots[pos].attack.max(0));
                hp = hp.saturating_add(friendly.slots[pos].health.max(0));
            }
            if atk > 0 || hp > 0 {
                friendly.grant_stats(
                    index,
                    atk.saturating_mul(mult),
                    hp.saturating_mul(mult),
                    templates,
                );
            }
        }
    }
}

fn trigger_snapshot_deathrattles(
    friendly: &mut Board,
    opposing: &mut Board,
    pools: CombatPools<'_>,
    random: &mut TrialRandom,
    issued: &mut u16,
    predicate: impl Fn(&Board, &Unit) -> bool,
) {
    let static_effects = pools.static_effects[usize::from(friendly.side_index)];
    let repeats = friendly.deathrattle_repeats(static_effects, pools.templates);
    let mut snapshot = [None; MAX_BOARD_SIZE];
    let mut snap_len = 0;
    for (pos, unit) in friendly.slots[..friendly.len()].iter().enumerate() {
        if !unit.is_dead() && predicate(friendly, unit) {
            snapshot[snap_len] = Some((pos, *unit));
            snap_len += 1;
        }
    }
    let empty_wave = DeathWave::default();
    for (pos, unit) in snapshot[..snap_len].iter().flatten().copied() {
        friendly.trigger_unit_deathrattles(
            unit,
            (pos + 1).min(friendly.len()),
            opposing,
            &empty_wave,
            pools,
            repeats,
            random,
            issued,
        );
    }
    settle_deaths(friendly, opposing, pools, random, issued);
}

fn start_of_combat(
    boards: &mut [Board; 2],
    first_side: usize,
    pools: CombatPools<'_>,
    random: &mut TrialRandom,
    issued: &mut u16,
) {
    let templates = pools.templates;
    let mut side = first_side;
    let mut passes = 0;
    while passes < 2 {
        let (friendly, opposing) = split_boards(boards, side);
        let static_effects = pools.static_effects[usize::from(friendly.side_index)];
        let flen = friendly.len();
        let found = friendly.slots[..flen]
            .iter_mut()
            .enumerate()
            .find_map(|(index, unit)| {
                if unit.bit(ubits::SOC_CONSUMED) {
                    return None;
                }
                let tpl = unit.tpl(templates);
                let soc = tpl.start_of_combat;
                let rule = tpl.start_of_combat_rule;
                let extra_rule = tpl.extra_start_of_combat_rule;
                if soc.is_some() || rule.is_some() || extra_rule.is_some() {
                    unit.set_bit(ubits::SOC_CONSUMED, true);
                    Some((index, unit.serial, soc, rule, extra_rule))
                } else {
                    None
                }
            });
        if let Some((_index, unit_serial, soc, rule, extra_rule)) = found {
            passes = 0;
            let repeats = friendly.soc_repeat_count(static_effects);
            for _ in 0..repeats {
                let Some(cur_pos) = friendly.slots[..friendly.len()]
                    .iter()
                    .position(|u| u.serial == unit_serial)
                else {
                    break;
                };
                if let Some(effect) = soc {
                    match effect {
                        StartOfCombat::BuffWarband { attack, health } => {
                            let (atk, hp) = if friendly.slots[cur_pos]
                                .tpl(templates)
                                .on_lose_shield
                                .is_some()
                            {
                                (
                                    friendly.slots[cur_pos].mut_a,
                                    i32::from(friendly.slots[cur_pos].mut_b),
                                )
                            } else {
                                (i32::from(attack), i32::from(health))
                            };
                            for pos in 0..friendly.len() {
                                if !friendly.slots[pos].is_dead() {
                                    friendly.grant_stats(pos, atk, hp, templates);
                                }
                            }
                        }
                        StartOfCombat::AttackImmediately => {
                            friendly.slots[cur_pos].queue_attacks(1, issued);
                        }
                        StartOfCombat::AttackMultipleTimes { count } => {
                            friendly.slots[cur_pos].queue_attacks(count.get(), issued);
                        }
                        StartOfCombat::DamageOtherMinions { damage, hits } => {
                            let source = friendly.slots[cur_pos].serial;
                            let mut any_enemy_hit_3plus = false;
                            for _ in 0..hits.get() {
                                for position in 0..friendly.len() {
                                    if position != cur_pos
                                        && friendly.receive_effect_damage(
                                            position,
                                            damage.into(),
                                            0,
                                            pools,
                                        )
                                    {
                                        friendly.credit_effect_damage(
                                            cur_pos,
                                            damage.into(),
                                            pools,
                                        );
                                    }
                                }
                                for position in 0..opposing.len() {
                                    if opposing.receive_effect_damage(
                                        position,
                                        damage.into(),
                                        source,
                                        pools,
                                    ) {
                                        friendly.credit_effect_damage(
                                            cur_pos,
                                            damage.into(),
                                            pools,
                                        );
                                        any_enemy_hit_3plus |= damage >= 3;
                                    }
                                }
                            }
                            friendly.resolve_damage_taken(pools, random);
                            opposing.resolve_damage_taken(pools, random);
                            friendly.resolve_shield_loss(pools, random);
                            opposing.resolve_shield_loss(pools, random);
                            if any_enemy_hit_3plus {
                                opposing.trigger_reckoning(friendly, cur_pos);
                            }
                            settle_deaths(friendly, opposing, pools, random, issued);
                        }
                    }
                }
                for next_rule in [rule, extra_rule].into_iter().flatten() {
                    if let Some(cur_pos) = friendly.slots[..friendly.len()]
                        .iter()
                        .position(|u| u.serial == unit_serial)
                    {
                        execute_unit_soc_rule(
                            friendly, opposing, cur_pos, next_rule, pools, random, issued,
                        );
                    }
                }
            }
        } else if let Some((hand_idx, in_hand)) = friendly.hand[..usize::from(friendly.hand_len)]
            .iter_mut()
            .enumerate()
            .find_map(|(i, unit)| {
                if unit.bit(ubits::IN_HAND_SOC_CONSUMED) {
                    return None;
                }
                let soc = unit.tpl(templates).in_hand_soc?;
                unit.set_bit(ubits::IN_HAND_SOC_CONSUMED, true);
                Some((i, soc))
            })
        {
            passes = 0;
            let repeats = friendly.soc_repeat_count(static_effects);
            let hand_unit = friendly.hand[hand_idx];
            for _ in 0..repeats {
                match in_hand {
                    InHandStartOfCombat::SummonCopy { double_stats } => {
                        let mut copy = Board::clean_revivable_copy(hand_unit);
                        if double_stats {
                            copy.attack = copy.attack.saturating_mul(2);
                            copy.reborn_attack = copy.reborn_attack.saturating_mul(2);
                            copy.health = copy.health.saturating_mul(2);
                        }
                        let copy = friendly.before_summoning_from_hand(copy);
                        friendly.insert(friendly.len(), copy, pools);
                    }
                }
            }
        } else {
            passes += 1;
        }
        side ^= 1;
    }
}

fn roll_first_attacker(boards: &[Board; 2], random: &mut TrialRandom) -> usize {
    match boards[0].len.cmp(&boards[1].len) {
        std::cmp::Ordering::Greater => 0,
        std::cmp::Ordering::Less => 1,
        std::cmp::Ordering::Equal => usize::from(random.choose(2)),
    }
}

#[inline(always)]
fn fight(
    boards: &mut [Board; 2],
    random: &mut TrialRandom,
    first_attacker: Option<usize>,
    pools: CombatPools<'_>,
) -> Option<FightResult> {
    fight_impl::<false>(boards, random, first_attacker, pools, None, None)
}

fn fight_impl<const TRACE: bool>(
    boards: &mut [Board; 2],
    random: &mut TrialRandom,
    first_attacker: Option<usize>,
    pools: CombatPools<'_>,
    mut trace: Option<FightObserver<'_>>,
    mut friendly_first: Option<&mut bool>,
) -> Option<FightResult> {
    if boards.iter().all(|board| {
        let se = pools.static_effects[usize::from(board.side_index)];
        !board.bbit(bbits::TENTACULAR_PENDING)
            && board.boon_of_beetles == 0
            && board.diremuck_summons == 0
            && board.resummon_len == 0
            && board.space_queue_len == 0
            && (board.start_mode_is_snapshot || se.start_effects_len == 0)
    }) && let Some(result) = opening_outcome(boards, pools.templates)
    {
        if let Some(slot) = friendly_first.as_deref_mut() {
            *slot = boards[0].len >= boards[1].len;
        }
        return Some(result);
    }
    let initial_lens = (boards[0].len, boards[1].len);
    let mut side = first_attacker.unwrap_or_else(|| roll_first_attacker(boards, random));
    if let Some(slot) = friendly_first.as_deref_mut() {
        *slot = side == 0;
    }
    if TRACE {
        match trace.as_mut() {
            Some(FightObserver::Full(t)) => {
                let reason = if first_attacker.is_some() {
                    "logged opener"
                } else if boards[0].len == boards[1].len {
                    "coin flip"
                } else {
                    "more minions"
                };
                t.lines.push(format!(
                    "First attacker: {} ({}v{}, {reason})",
                    CombatTracer::side_tag(side as u8),
                    boards[0].len(),
                    boards[1].len()
                ));
            }
            Some(FightObserver::Swings(s)) => {
                s.record_first_attacker(
                    side,
                    first_attacker.is_none() && boards[0].len == boards[1].len,
                );
            }
            None => {}
        }
    }
    let mut passes = 0;
    let mut reactions = Reactions {
        issued: 0,
        remaining_strikes: MAX_ATTACKS,
    };
    for index in [side, side ^ 1] {
        let board = &mut boards[index];
        board.set_bbit(
            bbits::DEFER_SPACE_SUMMONS,
            !board.start_mode_is_snapshot
                && pools.static_effects[usize::from(board.side_index)].season_15,
        );
        if board.bbit(bbits::BLESSED_OR_BLIGHTED) {
            board.set_bbit(bbits::BLESSED_OR_BLIGHTED, false);
            if board.len != 0 {
                board.slots[0].grant_divine_shield();
                let last = board.len() - 1;
                board.slots[last].add_flag_bits(Keyword::Reborn.bit());
            }
        }
        if board.bbit(bbits::ANOMALOUS_TWIN) {
            board.set_bbit(bbits::ANOMALOUS_TWIN, false);
            board.summon_anomalous_twin(pools);
        }
    }
    let mut space_summoned = false;
    let any_precombat = boards.iter().any(|board| !board.start_mode_is_snapshot);
    if any_precombat {
        for phase in [
            StartPhase::Anomaly,
            StartPhase::Trinket,
            StartPhase::QuestReward,
            StartPhase::TavernSpell,
            StartPhase::HeroPower,
        ] {
            for index in [side, side ^ 1] {
                if boards[index].start_mode_is_snapshot {
                    continue;
                }
                let static_effects = pools.static_effects[usize::from(boards[index].side_index)];
                let start_len =
                    usize::from(static_effects.start_effects_len).min(MAX_SIDE_START_EFFECTS);
                for (slot_idx, effect) in static_effects.start_effects[..start_len]
                    .iter()
                    .enumerate()
                    .filter_map(|(i, e)| e.map(|e| (i, e)))
                {
                    if static_effects.start_phase_at(slot_idx) == phase {
                        let mut repeats = boards[index].soc_repeat_count(static_effects);
                        if phase == StartPhase::HeroPower {
                            repeats = repeats.saturating_add(usize::from(
                                static_effects.hero_power_extra_triggers,
                            ));
                        }
                        if let SideStartEffect::RapidReanimation { slot } = effect {
                            let idx = usize::from(slot.get() - 1);
                            let (friendly, opposing) = split_boards(boards, index);
                            if idx < friendly.len() && !friendly.slots[idx].is_dead() {
                                let copy = Board::clean_revivable_copy(friendly.slots[idx]);
                                for _ in 0..repeats {
                                    if let Some(saved_idx) = friendly.save_unit(copy) {
                                        friendly.push_space_summon(SpaceSummon::SavedExactCopy {
                                            saved_idx,
                                        });
                                    }
                                }
                                friendly.slots[idx].damage = friendly.slots[idx]
                                    .damage
                                    .saturating_add(friendly.slots[idx].health.max(0));
                                friendly.slots[idx].health = 0;
                                friendly.slots[idx].set_bit(ubits::LETHAL_HIT, true);
                                friendly.slots[idx].killed_by = 0;
                                settle_deaths(
                                    friendly,
                                    opposing,
                                    pools,
                                    random,
                                    &mut reactions.issued,
                                );
                            }
                        } else {
                            for _ in 0..repeats {
                                let (friendly, opposing) = split_boards(boards, index);
                                execute_side_start_effect(
                                    friendly,
                                    opposing,
                                    effect,
                                    pools,
                                    random,
                                    &mut reactions.issued,
                                );
                            }
                        }
                    }
                }
                if phase == StartPhase::HeroPower {
                    select_fragrant_phylactery_carrier(&mut boards[index], pools, random);
                    space_summoned |=
                        boards[index].summon_space_effects(pools, random, &mut reactions.issued);
                    if boards[index].bbit(bbits::WINGMEN) {
                        boards[index].set_bbit(bbits::WINGMEN, false);
                        if boards[index].len != 0 {
                            let static_effects =
                                pools.static_effects[usize::from(boards[index].side_index)];
                            let repeats = boards[index]
                                .soc_repeat_count(static_effects)
                                .saturating_add(usize::from(
                                    static_effects.hero_power_extra_triggers,
                                ));
                            for _ in 0..repeats {
                                let board = &mut boards[index];
                                if board.len == 0 {
                                    break;
                                }
                                let last = board.len() - 1;
                                for position in
                                    [Some(0), (last != 0).then_some(last)].into_iter().flatten()
                                {
                                    board.grant_stats(position, 2, 1, pools.templates);
                                    board.slots[position].queue_attacks(1, &mut reactions.issued);
                                }
                                reactions.drain_impl::<TRACE>(
                                    boards,
                                    pools,
                                    random,
                                    trace.as_mut().map(FightObserver::reborrow),
                                )?;
                                if let Some(result) = opening_outcome(boards, pools.templates) {
                                    return Some(result);
                                }
                            }
                        }
                    }
                } else {
                    space_summoned |=
                        boards[index].summon_space_effects(pools, random, &mut reactions.issued);
                }
                if reactions.issued > 0 {
                    reactions.drain_impl::<TRACE>(
                        boards,
                        pools,
                        random,
                        trace.as_mut().map(FightObserver::reborrow),
                    )?;
                }
                if let Some(result) = opening_outcome(boards, pools.templates) {
                    return Some(result);
                }
            }
        }
    }
    for index in [side, side ^ 1] {
        if boards[index].start_mode_is_snapshot {
            select_fragrant_phylactery_carrier(&mut boards[index], pools, random);
            space_summoned |=
                boards[index].summon_space_effects(pools, random, &mut reactions.issued);
        }
    }
    if let Some(result) = opening_outcome(boards, pools.templates) {
        return Some(result);
    }
    for index in [side, side ^ 1] {
        if boards[index].start_mode_is_snapshot && boards[index].bbit(bbits::WINGMEN) {
            boards[index].set_bbit(bbits::WINGMEN, false);
            if boards[index].len != 0 {
                let board = &mut boards[index];
                let last = board.len() - 1;
                for position in [Some(0), (last != 0).then_some(last)].into_iter().flatten() {
                    board.grant_stats(position, 2, 1, pools.templates);
                    board.slots[position].queue_attacks(1, &mut reactions.issued);
                }
                reactions.drain_impl::<TRACE>(
                    boards,
                    pools,
                    random,
                    trace.as_mut().map(FightObserver::reborrow),
                )?;
                if let Some(result) = opening_outcome(boards, pools.templates) {
                    return Some(result);
                }
            }
        }
    }
    if reactions.issued > 0 {
        reactions.drain_impl::<TRACE>(
            boards,
            pools,
            random,
            trace.as_mut().map(FightObserver::reborrow),
        )?;
        if let Some(result) = opening_outcome(boards, pools.templates) {
            return Some(result);
        }
    }
    if boards.iter().any(|board| {
        !board.start_mode_is_snapshot
            && (board.bbit(bbits::HAS_SOC)
                || board.has_in_hand_soc(pools.templates)
                || board.bbit(bbits::DEFER_SPACE_SUMMONS))
    }) {
        start_of_combat(boards, side, pools, random, &mut reactions.issued);
        for board in &mut *boards {
            board.set_bbit(bbits::HAS_SOC, false);
        }
        // Queue attacks from minion opening effects may open slots before the deferred summons.
        if boards
            .iter()
            .any(|board| board.bbit(bbits::DEFER_SPACE_SUMMONS))
            && reactions.issued > 0
        {
            reactions.drain_impl::<TRACE>(
                boards,
                pools,
                random,
                trace.as_mut().map(FightObserver::reborrow),
            )?;
        }
        for board in &mut *boards {
            board.set_bbit(bbits::DEFER_SPACE_SUMMONS, false);
        }
        for index in [side, side ^ 1] {
            if !boards[index].start_mode_is_snapshot {
                space_summoned |=
                    boards[index].summon_space_effects(pools, random, &mut reactions.issued);
            }
        }
        if reactions.issued > 0 {
            reactions.drain_impl::<TRACE>(
                boards,
                pools,
                random,
                trace.as_mut().map(FightObserver::reborrow),
            )?;
        }
        if TRACE && let Some(FightObserver::Full(t)) = trace.as_mut() {
            t.lines.push(format!(
                "After Start of Combat — Friendly: {} | Opponent: {}",
                t.format_board(&boards[0], pools.templates),
                t.format_board(&boards[1], pools.templates),
            ));
            t.push_step(
                "After Start of Combat",
                [&boards[0], &boards[1]],
                pools.templates,
                None,
                None,
                None,
            );
        }
        if let Some(result) = outcome(boards) {
            return Some(result);
        }
    }
    let _ = space_summoned;
    if first_attacker.is_none() && (boards[0].len, boards[1].len) != initial_lens {
        side = roll_first_attacker(boards, random);
        if let Some(slot) = friendly_first {
            *slot = side == 0;
        }
        if TRACE {
            match trace.as_mut() {
                Some(FightObserver::Full(t)) => {
                    t.lines.push(format!(
                        "Post-Start first attacker: {} ({}v{})",
                        CombatTracer::side_tag(side as u8),
                        boards[0].len(),
                        boards[1].len()
                    ));
                }
                Some(FightObserver::Swings(s)) => {
                    s.record_first_attacker(side, boards[0].len == boards[1].len);
                }
                None => {}
            }
        }
    }
    for _ in 0..MAX_ATTACKS {
        if let Some(attacker) = boards[side].next_attacker()
            && let Some(defender) = boards[side ^ 1].choose_target(pools.templates, random)
        {
            passes = 0;
            boards[side].advance_after(attacker);
            let first = boards[side].slots[attacker];
            reactions.strike_impl::<TRACE>(
                boards,
                side,
                attacker,
                defender,
                pools,
                random,
                trace.as_mut().map(FightObserver::reborrow),
            )?;
            if first.has(Keyword::Windfury, pools.templates)
                && let Some(attacker) = boards[side].slots[..boards[side].len()]
                    .iter()
                    .position(|unit| unit.serial == first.serial)
                && let Some(defender) = boards[side ^ 1].choose_target(pools.templates, random)
            {
                reactions.strike_impl::<TRACE>(
                    boards,
                    side,
                    attacker,
                    defender,
                    pools,
                    random,
                    trace.as_mut().map(FightObserver::reborrow),
                )?;
            }
        } else {
            passes += 1;
            if passes == 2 {
                return Some(FightResult::Stalled);
            }
        }
        if let Some(result) = outcome(boards) {
            return Some(result);
        }
        side ^= 1;
    }
    None
}

// An empty board can still receive a summon from hand during the opening
// (Flighty Scout). Check only otherwise terminal positions, and never replay
// the opening when starting from a first-attack snapshot.
#[inline(always)]
fn opening_outcome(boards: &[Board; 2], templates: &[UnitTemplate]) -> Option<FightResult> {
    let result = outcome(boards)?;
    if boards
        .iter()
        .any(|b| !b.start_mode_is_snapshot && b.has_in_hand_soc(templates))
    {
        return None;
    }
    Some(result)
}

#[inline(always)]
fn outcome([left, right]: &[Board; 2]) -> Option<FightResult> {
    if left.bbit(bbits::DEFER_SPACE_SUMMONS) || right.bbit(bbits::DEFER_SPACE_SUMMONS) {
        return None;
    }
    match (left.len == 0, right.len == 0) {
        (true, true) => Some(FightResult::MutualElimination),
        (true, false) => Some(FightResult::Winner(1)),
        (false, true) => Some(FightResult::Winner(0)),
        (false, false) => None,
    }
}

#[cfg(test)]
#[inline(always)]
fn attack(
    attackers: &mut Board,
    defenders: &mut Board,
    attacker: usize,
    defender: usize,
    pools: CombatPools<'_>,
    random: &mut TrialRandom,
    issued: &mut u16,
) {
    attack_impl::<false>(
        attackers, defenders, attacker, defender, pools, random, issued, None, false,
    );
}

#[allow(clippy::too_many_arguments)]
fn attack_impl<const TRACE: bool>(
    attackers: &mut Board,
    defenders: &mut Board,
    attacker: usize,
    defender: usize,
    pools: CombatPools<'_>,
    random: &mut TrialRandom,
    issued: &mut u16,
    mut trace: Option<FightObserver<'_>>,
    is_reaction: bool,
) {
    let templates = pools.templates;
    let trace_open = if TRACE {
        if let Some(FightObserver::Full(t)) = trace.as_ref() {
            let att_s = attackers.side_index;
            let def_s = defenders.side_index;
            let att_name = t.unit_name(att_s, &attackers.slots[attacker]);
            let def_name = t.unit_name(def_s, &defenders.slots[defender]);
            let att_label = t.format_unit(att_s, &attackers.slots[attacker], templates);
            let def_label = t.format_unit(def_s, &defenders.slots[defender], templates);
            let att_shield = attackers.slots[attacker].has(Keyword::DivineShield, templates);
            let def_shield = defenders.slots[defender].has(Keyword::DivineShield, templates);
            let cleave = attackers.slots[attacker].has(Keyword::Cleave, templates);
            let cleave_left = (cleave && defender > 0)
                .then(|| t.unit_name(def_s, &defenders.slots[defender - 1]));
            let cleave_right = (cleave && defender + 1 < defenders.len())
                .then(|| t.unit_name(def_s, &defenders.slots[defender + 1]));
            Some((
                att_s,
                def_s,
                att_name,
                def_name,
                att_label,
                def_label,
                att_shield,
                def_shield,
                cleave_left,
                cleave_right,
            ))
        } else {
            None
        }
    } else {
        None
    };
    let swing_open = if TRACE {
        if matches!(trace, Some(FightObserver::Swings(_))) {
            let att_unit = &attackers.slots[attacker];
            let def_unit = &defenders.slots[defender];
            let cleave = att_unit.has(Keyword::Cleave, templates)
                || att_unit.tpl(templates).excess_damage_cleave > 0;
            Some((
                usize::from(attackers.side_index),
                usize::from(defenders.side_index),
                att_unit.serial,
                def_unit.serial,
                att_unit.has(Keyword::DivineShield, templates),
                def_unit.has(Keyword::DivineShield, templates),
                att_unit
                    .attack
                    .max(0)
                    .saturating_add(att_unit.health.max(0)),
                def_unit
                    .attack
                    .max(0)
                    .saturating_add(def_unit.health.max(0)),
                cleave,
                cleave && defender > 0 && defender + 1 < defenders.len(),
            ))
        } else {
            None
        }
    } else {
        None
    };
    let attacker_static = pools.static_effects[usize::from(attackers.side_index)];
    let attacker_serial = attackers.slots[attacker].serial;
    let immune_while_attacking = attackers.grants_attack_immunity(attacker, templates);
    let attacker_is_dragon = attackers.slots[attacker].is_tribe(Tribe::Dragon);
    let attacker_is_beast = attackers.slots[attacker].is_tribe(Tribe::Beast);
    let attacker_is_quilboar = attackers.slots[attacker].is_tribe(Tribe::Quilboar);
    let attacker_is_demon = attackers.slots[attacker].is_tribe(Tribe::Demon);
    let attacker_tpl = attackers.slots[attacker].tpl(templates);
    let attacker_had_rally = attacker_tpl.rally.is_some()
        || attacker_tpl.extra_rally.is_some()
        || attackers.slots[attacker].extra_rally_atk > 0;
    if defenders.active_hooks & hooks::COMBAT_MISSION != 0 {
        defenders.advance_mission(
            defender,
            crate::CombatMissionEvent::Attacked,
            1,
            pools,
            false,
        );
    }
    if (defenders.active_hooks & hooks::ATTACKED) != 0 {
        match defenders.slots[defender].tpl(templates).on_attacked {
            Some(crate::OnAttackedEffect::ShieldOther { count }) => {
                for _ in 0..count.get() {
                    let mut candidates = [0_usize; MAX_BOARD_SIZE];
                    let mut len = 0;
                    for (idx, unit) in defenders.slots[..defenders.len()].iter().enumerate() {
                        if idx != defender
                            && !unit.is_dead()
                            && !unit.has(Keyword::DivineShield, templates)
                        {
                            candidates[len] = idx;
                            len += 1;
                        }
                    }
                    if len == 0 {
                        break;
                    }
                    let target = candidates[usize::from(random.choose(len as u8))];
                    defenders.grant_bonus_keyword(target, Keyword::DivineShield, templates, random);
                }
            }
            Some(crate::OnAttackedEffect::GainHandCards { count }) => {
                for _ in 0..count.get() {
                    defenders.add_to_hand(Unit::default(), pools);
                }
            }
            None => {}
        }
    }
    trigger_defend_secrets(defenders, defender, pools, random);
    if (defenders.active_hooks & hooks::TAUNT_ATTACKED) != 0
        && defenders.slots[defender].has(Keyword::Taunt, templates)
    {
        let mut taunt_buff = (0_i32, 0_i32);
        for unit in &defenders.slots[..defenders.len()] {
            if !unit.is_dead()
                && let Some(OnFriendlyTauntAttackedEffect::BuffWarband { attack, health }) =
                    unit.tpl(templates).on_friendly_taunt_attacked
            {
                taunt_buff.0 = taunt_buff.0.saturating_add(i32::from(attack));
                taunt_buff.1 = taunt_buff.1.saturating_add(i32::from(health));
            }
        }
        if taunt_buff != (0, 0) {
            for pos in 0..defenders.len() {
                if !defenders.slots[pos].is_dead() {
                    defenders.grant_stats(pos, taunt_buff.0, taunt_buff.1, templates);
                }
            }
        }
    }
    // "Whenever a friendly minion attacks" triggers fire before combat damage.
    if attacker_static.ceremonial_sword_attack > 0 {
        attackers.grant_stats(
            attacker,
            i32::from(attacker_static.ceremonial_sword_attack),
            0,
            templates,
        );
    }
    if attacker_is_beast && attackers.kibble_beast_attack > 0 {
        let atk = i32::from(attackers.kibble_beast_attack);
        attackers.grant_stats(attacker, atk, 0, templates);
        let step = 4_u16.saturating_mul(u16::from(attacker_static.kibble_stacks.max(1)));
        attackers.kibble_beast_attack = attackers.kibble_beast_attack.saturating_add(step);
    }
    if attacker_is_dragon && attackers.faerie_dragon_scale_charges > 0 {
        attackers.faerie_dragon_scale_charges -= 1;
        attackers.grant_bonus_keyword(attacker, Keyword::DivineShield, templates, random);
    }
    if attacker_is_beast && attacker_static.lionfish_portrait_count > 0 {
        let stacks = i32::from(attacker_static.lionfish_portrait_count);
        attackers.grant_stats(
            attacker,
            4_i32.saturating_mul(stacks),
            2_i32.saturating_mul(stacks),
            templates,
        );
    }
    let mut gem_count = 0_u32;
    let mut warband_gems = 0_u32;
    let mut dragon_buff = (0_u32, 0_u32);
    let mut beast_buff = (0_u32, 0_u32);
    let mut blessing_casts = 0_u16;
    if (attackers.active_hooks & hooks::FRIENDLY_ATTACK) != 0 {
        for (index, unit) in attackers.slots[..attackers.len()].iter().enumerate() {
            match unit.tpl(templates).on_friendly_attack {
                Some(OnFriendlyAttackEffect::RallyWarbandBloodGems { gems })
                    if !unit.is_dead() && attacker_had_rally =>
                {
                    warband_gems += u32::from(gems.get());
                }
                Some(OnFriendlyAttackEffect::ProdigiousTusker { gems }) if index != attacker => {
                    gem_count = gem_count.saturating_add(u32::from(gems.get()));
                }
                Some(OnFriendlyAttackEffect::RoaringRecruiter { attack, health })
                    if index != attacker && attacker_is_dragon =>
                {
                    dragon_buff.0 = dragon_buff.0.saturating_add(u32::from(attack));
                    dragon_buff.1 = dragon_buff.1.saturating_add(u32::from(health));
                }
                Some(OnFriendlyAttackEffect::CastGoldrinnBlessing { count })
                    if index != attacker && !unit.is_dead() && attacker_is_beast =>
                {
                    blessing_casts += u16::from(count.get());
                }
                Some(OnFriendlyAttackEffect::CageGnawer { attack, health })
                    if attacker_is_beast =>
                {
                    beast_buff.0 = beast_buff.0.saturating_add(u32::from(attack));
                    beast_buff.1 = beast_buff.1.saturating_add(u32::from(health));
                }
                _ => {}
            }
        }
    }
    if gem_count > 0 {
        attackers.play_blood_gem(attacker, gem_count, templates, random, 0);
    }
    if warband_gems != 0 {
        for pos in 0..attackers.len() {
            if !attackers.slots[pos].is_dead() {
                attackers.play_blood_gem(pos, warband_gems, templates, random, 0);
            }
        }
    }
    if dragon_buff != (0, 0) {
        attackers.grant_stats(
            attacker,
            i32::try_from(dragon_buff.0).unwrap_or(i32::MAX),
            i32::try_from(dragon_buff.1).unwrap_or(i32::MAX),
            templates,
        );
    }
    if beast_buff != (0, 0) {
        let atk = i32::try_from(beast_buff.0).unwrap_or(i32::MAX);
        let hp = i32::try_from(beast_buff.1).unwrap_or(i32::MAX);
        for idx in 0..attackers.len() {
            if attackers.slots[idx].is_tribe(Tribe::Beast) {
                attackers.grant_stats(idx, atk, hp, templates);
            }
        }
    }
    for _ in 0..blessing_casts {
        attackers.cast_combat_spell(CombatSpell::GoldrinnBlessing, pools, random, true);
    }
    let rally_repeats = 1 + usize::from(attacker_static.extra_rally_triggers);
    for _ in 0..rally_repeats {
        if attackers.slots[attacker].is_dead() {
            break;
        }
        let tpl = attackers.slots[attacker].tpl(templates);
        let r1 = tpl.rally;
        let r2 = tpl.extra_rally;
        let extra_atk = attackers.slots[attacker].extra_rally_atk;
        if r1.is_none() && r2.is_none() && extra_atk == 0 {
            break;
        }
        let r3 = (extra_atk > 0)
            .then_some(RallyEffect::BuffBeastAttackAndGrantRally { attack: extra_atk });
        for effect in [r1, r2, r3].into_iter().flatten() {
            if attackers.slots[attacker].is_dead() {
                break;
            }
            trigger_rally(
                effect, attackers, defenders, attacker, defender, pools, random, issued,
            );
        }
    }
    // A Rally kill can end the attack before the chosen defender retaliates.
    if !defenders.slots[defender].is_dead() {
        let defending = defenders.slots[defender];
        let defending_is_demon = defending.is_tribe(Tribe::Demon);
        let mut attacker_demon_hits = 0_u8;
        let attacking_atk = attackers.slots[attacker].attack;
        let mut attacker_triggered_reckoning = false;
        let mut defender_triggered_reckoning = false;
        attackers.slots[attacker].clear(Keyword::Stealth);
        let (dealt, excess) = attackers.strike(attacker, defenders, defender, true, pools);
        if dealt {
            attackers.slots[attacker].clear(Keyword::Venomous);
            if defenders.slots[defender].is_dead() {
                defenders.slots[defender].set_bit(ubits::KILLED_BY_ATTACK, true);
            }
            if attacker_is_demon {
                attacker_demon_hits += 1;
            }
            if resilient_damage(defending, attacking_atk, templates) >= 3 {
                attacker_triggered_reckoning = true;
            }
        }
        let retaliated = !immune_while_attacking
            && defenders
                .strike_with(defender, defending, attackers, attacker, false, pools)
                .0;
        if retaliated {
            defenders.slots[defender].clear(Keyword::Venomous);
            if defending.attack >= 3 {
                defender_triggered_reckoning = true;
            }
        }
        if attackers.slots[attacker].has(Keyword::Cleave, templates) {
            if defender > 0
                && attackers
                    .strike(attacker, defenders, defender - 1, false, pools)
                    .0
            {
                attackers.slots[attacker].clear(Keyword::Venomous);
                if defenders.slots[defender - 1].is_dead() {
                    defenders.slots[defender - 1].set_bit(ubits::KILLED_BY_ATTACK, true);
                }
                if attacker_is_demon {
                    attacker_demon_hits += 1;
                }
                if attacking_atk >= 3 {
                    attacker_triggered_reckoning = true;
                }
            }
            if defender + 1 < defenders.len()
                && attackers
                    .strike(attacker, defenders, defender + 1, false, pools)
                    .0
            {
                attackers.slots[attacker].clear(Keyword::Venomous);
                if defenders.slots[defender + 1].is_dead() {
                    defenders.slots[defender + 1].set_bit(ubits::KILLED_BY_ATTACK, true);
                }
                if attacker_is_demon {
                    attacker_demon_hits += 1;
                }
                if attacking_atk >= 3 {
                    attacker_triggered_reckoning = true;
                }
            }
        }
        let cleave = attackers.slots[attacker]
            .tpl(templates)
            .excess_damage_cleave;
        if cleave > 0 && excess > 0 && defenders.slots[defender].is_dead() {
            let left = defender.checked_sub(1);
            let right = (defender + 1 < defenders.len()).then_some(defender + 1);
            let targets = match (left, right) {
                (Some(left), Some(right)) if cleave == 1 => {
                    [Some([left, right][random.choose(2) as usize]), None]
                }
                _ => [left, right],
            };
            let source_serial = attackers.slots[attacker].serial;
            for target_index in targets.into_iter().flatten() {
                if defenders.receive_effect_damage(target_index, excess, source_serial, pools) {
                    attackers.credit_effect_damage(attacker, excess, pools);
                    attacker_triggered_reckoning |= excess >= 3;
                }
                if defenders.slots[target_index].is_dead() {
                    defenders.slots[target_index].set_bit(ubits::KILLED_BY_ATTACK, true);
                }
            }
        }
        for _ in 0..attacker_demon_hits {
            attackers.on_demon_dealt_damage(attacker_serial, templates);
        }
        if retaliated && defending_is_demon {
            defenders.on_demon_dealt_damage(defending.serial, templates);
        }
        if attacker_triggered_reckoning {
            defenders.trigger_reckoning(attackers, attacker);
        }
        if defender_triggered_reckoning {
            attackers.trigger_reckoning(defenders, defender);
        }
    }
    // "After a friendly minion attacks" triggers (Jar o' Gems, Ravaging Scorpid, Deathstrider).
    if attacker_is_quilboar && attacker_static.jar_o_gems_count > 0 {
        let stacks = u32::from(attacker_static.jar_o_gems_count);
        for index in 0..attackers.len() {
            if !attackers.slots[index].is_dead() && attackers.slots[index].is_tribe(Tribe::Quilboar)
            {
                attackers.play_blood_gem(index, stacks, templates, random, 0);
            }
        }
    }
    let mut beetle_buff = (0_u16, 0_u16);
    let mut deathstrider_triggers = 0_u16;
    let mut devolitionist_damage = 0_i32;
    if (attackers.active_hooks & hooks::FRIENDLY_ATTACK) != 0 {
        for unit in &attackers.slots[..attackers.len()] {
            if unit.is_dead() && unit.serial != attacker_serial {
                continue;
            }
            match unit.tpl(templates).on_friendly_attack {
                Some(OnFriendlyAttackEffect::RavagingScorpid { attack, health })
                    if !unit.is_dead() =>
                {
                    beetle_buff.0 = beetle_buff.0.saturating_add(attack);
                    beetle_buff.1 = beetle_buff.1.saturating_add(health);
                }
                Some(OnFriendlyAttackEffect::Deathstrider { repeats })
                    if attacker_had_rally && !unit.is_dead() =>
                {
                    deathstrider_triggers =
                        deathstrider_triggers.saturating_add(u16::from(repeats.get()));
                }
                Some(OnFriendlyAttackEffect::Devolitionist { multiplier })
                    if unit.serial == attacker_serial =>
                {
                    devolitionist_damage = devolitionist_damage.saturating_add(
                        unit.attack
                            .max(0)
                            .saturating_mul(i32::from(multiplier.get())),
                    );
                }
                _ => {}
            }
        }
    }
    if devolitionist_damage > 0 {
        let best_hp = defenders.slots[..defenders.len()]
            .iter()
            .filter(|unit| !unit.is_dead())
            .map(|unit| unit.health)
            .max();
        if let Some(best_hp) = best_hp {
            let mut ties = [0_usize; MAX_BOARD_SIZE];
            let mut tie_count = 0;
            for (index, unit) in defenders.slots[..defenders.len()].iter().enumerate() {
                if !unit.is_dead() && unit.health == best_hp {
                    ties[tie_count] = index;
                    tie_count += 1;
                }
            }
            let target_idx = ties[random.choose(tie_count as u8) as usize];
            if defenders.receive_effect_damage(
                target_idx,
                devolitionist_damage,
                attacker_serial,
                pools,
            ) && devolitionist_damage >= 3
            {
                defenders.trigger_reckoning(attackers, attacker);
            }
        }
    }
    if beetle_buff != (0, 0) {
        attackers.improve_beetles(beetle_buff.0, beetle_buff.1, templates);
    }
    if deathstrider_triggers > 0 {
        let base_repeats = attackers.deathrattle_repeats(attacker_static, templates);
        for _ in 0..deathstrider_triggers {
            if let Some((pos, carrier)) = attackers.slots[..attackers.len()]
                .iter()
                .enumerate()
                .find(|(_, unit)| !unit.is_dead() && unit.has_any_deathrattle())
                .map(|(pos, &unit)| (pos, unit))
            {
                let empty_wave = DeathWave::default();
                attackers.trigger_unit_deathrattles(
                    carrier,
                    pos + 1,
                    defenders,
                    &empty_wave,
                    pools,
                    base_repeats,
                    random,
                    issued,
                );
            }
        }
    }
    if attacker_static.combat_aura.volatile_venom && !attackers.slots[attacker].is_dead() {
        let unit = &mut attackers.slots[attacker];
        unit.damage = unit.damage.saturating_add(unit.health);
        unit.health = 0;
        unit.set_bit(ubits::LETHAL_HIT, true);
    }
    attackers.resolve_damage_taken(pools, random);
    defenders.resolve_damage_taken(pools, random);
    attackers.resolve_venomous_loss(pools);
    defenders.resolve_venomous_loss(pools);
    attackers.resolve_shield_loss(pools, random);
    defenders.resolve_shield_loss(pools, random);
    let any_dead_before_settle = if TRACE {
        attackers.has_dead() || defenders.has_dead()
    } else {
        false
    };
    if TRACE
        && let Some(FightObserver::Swings(s)) = trace.as_mut()
        && let Some((
            att_s,
            def_s,
            att_serial,
            def_serial,
            att_had_shield,
            def_had_shield,
            att_stats_before,
            def_stats_before,
            att_had_cleave,
            cleave_hit_three,
        )) = swing_open
    {
        let att_u = &attackers.slots[attacker];
        let def_u = &defenders.slots[defender];
        let att_stats_after = att_u.attack.max(0).saturating_add(att_u.health.max(0));
        let def_stats_after = def_u.attack.max(0).saturating_add(def_u.health.max(0));
        let att_neutered = att_stats_before >= 30 && att_stats_after <= 10;
        let def_neutered = def_stats_before >= 30 && def_stats_after <= 10;
        s.record_attack_outcome(
            att_s,
            def_s,
            att_serial,
            def_serial,
            att_u.is_dead(),
            def_u.is_dead(),
            att_had_shield,
            def_had_shield,
            def_neutered,
            att_neutered,
            att_had_cleave,
            cleave_hit_three,
        );
    }
    if TRACE
        && let Some(FightObserver::Full(t)) = trace.as_mut()
        && let Some((
            att_s,
            def_s,
            att_name,
            def_name,
            att_label,
            def_label,
            att_shield,
            def_shield,
            cleave_left,
            cleave_right,
        )) = trace_open
    {
        t.step += 1;
        let reaction_tag = if is_reaction { " [bonus attack]" } else { "" };
        let mut notes = Vec::new();
        if att_shield && !attackers.slots[attacker].has(Keyword::DivineShield, templates) {
            notes.push("attacker DS popped");
        }
        if def_shield && !defenders.slots[defender].has(Keyword::DivineShield, templates) {
            notes.push("defender DS popped");
        }
        if attackers.slots[attacker].is_dead() {
            notes.push("attacker died");
        }
        if defenders.slots[defender].is_dead() {
            notes.push("defender died");
        }
        let notes_suffix = if notes.is_empty() {
            String::new()
        } else {
            format!(" [{}]", notes.join(", "))
        };
        let step_label = format!(
            "#{} {} {att_name}{reaction_tag} -> {} {def_name}{notes_suffix}",
            t.step,
            CombatTracer::side_tag(att_s),
            CombatTracer::side_tag(def_s),
        );
        let has_left = cleave_left.is_some();
        if let Some(left_name) = cleave_left {
            let dead_suffix = if defenders.slots[defender - 1].is_dead() {
                " (killed)"
            } else {
                ""
            };
            t.lines.push(format!(
                "{}. [{}] {att_label}{reaction_tag} -> [{}] {def_label}{notes_suffix} | cleave hit {left_name}{dead_suffix}",
                t.step,
                CombatTracer::side_tag(att_s),
                CombatTracer::side_tag(def_s),
            ));
        }
        if let Some(right_name) = cleave_right {
            let dead_suffix = if defenders.slots[defender + 1].is_dead() {
                " (killed)"
            } else {
                ""
            };
            if !has_left {
                t.lines.push(format!(
                    "{}. [{}] {att_label}{reaction_tag} -> [{}] {def_label}{notes_suffix} | cleave hit {right_name}{dead_suffix}",
                    t.step,
                    CombatTracer::side_tag(att_s),
                    CombatTracer::side_tag(def_s),
                ));
            } else {
                t.lines
                    .push(format!("   cleave hit {right_name}{dead_suffix}"));
            }
        }
        if !has_left
            && !t
                .lines
                .last()
                .is_some_and(|l| l.starts_with(&format!("{}. ", t.step)))
        {
            t.lines.push(format!(
                "{}. [{}] {att_label}{reaction_tag} -> [{}] {def_label}{notes_suffix}",
                t.step,
                CombatTracer::side_tag(att_s),
                CombatTracer::side_tag(def_s),
            ));
        }
        let board_refs = if att_s == 0 {
            [&*attackers, &*defenders]
        } else {
            [&*defenders, &*attackers]
        };
        t.push_step(
            step_label,
            board_refs,
            templates,
            Some((att_s, attacker)),
            Some((def_s, defender)),
            None,
        );
    }
    settle_deaths(attackers, defenders, pools, random, issued);
    if TRACE && let Some(obs) = trace {
        let (friendly, opposing) = if attackers.side_index == 0 {
            (attackers, defenders)
        } else {
            (defenders, attackers)
        };
        match obs {
            FightObserver::Full(t) if any_dead_before_settle => {
                t.lines.push(format!(
                    "   Boards after wave — Friendly: {} | Opponent: {}",
                    t.format_board(friendly, templates),
                    t.format_board(opposing, templates),
                ));
                t.push_step(
                    "After deaths / summons",
                    [friendly, opposing],
                    templates,
                    None,
                    None,
                    None,
                );
            }
            FightObserver::Swings(s) => {
                let mut f_serials = [0_u16; MAX_BOARD_SIZE];
                let mut f_len = 0_usize;
                for u in &friendly.slots[..friendly.len()] {
                    if !u.is_dead() && f_len < MAX_BOARD_SIZE {
                        f_serials[f_len] = u.serial;
                        f_len += 1;
                    }
                }
                let mut o_serials = [0_u16; MAX_BOARD_SIZE];
                let mut o_len = 0_usize;
                for u in &opposing.slots[..opposing.len()] {
                    if !u.is_dead() && o_len < MAX_BOARD_SIZE {
                        o_serials[o_len] = u.serial;
                        o_len += 1;
                    }
                }
                s.record_post_deaths(&f_serials[..f_len], &o_serials[..o_len]);
            }
            FightObserver::Full(_) => {}
        }
    }
}

fn settle_deaths(
    attackers: &mut Board,
    defenders: &mut Board,
    pools: CombatPools<'_>,
    random: &mut TrialRandom,
    issued: &mut u16,
) {
    if !attackers.has_dead() && !defenders.has_dead() {
        return;
    }
    loop {
        if !attackers.has_dead() && !defenders.has_dead() {
            break;
        }
        let mut attacking_wave = attackers.remove_dead(pools.templates);
        let mut defending_wave = defenders.remove_dead(pools.templates);
        attackers.record_deaths(defenders, &attacking_wave, &defending_wave, pools, random);
        defenders.record_deaths(attackers, &defending_wave, &attacking_wave, pools, random);
        attackers.resolve_deathrattles_and_avenge(
            defenders,
            &mut attacking_wave,
            &defending_wave,
            pools,
            random,
            issued,
        );
        defenders.resolve_deathrattles_and_avenge(
            attackers,
            &mut defending_wave,
            &attacking_wave,
            pools,
            random,
            issued,
        );
        if pools.static_effects[usize::from(attackers.side_index)].season_15 {
            attackers.awaken_deity(pools, random);
        }
        if pools.static_effects[usize::from(defenders.side_index)].season_15 {
            defenders.awaken_deity(pools, random);
        }
        if attacking_wave.len > 0 {
            attackers.resolve_reborn(&attacking_wave, pools);
        }
        if defending_wave.len > 0 {
            defenders.resolve_reborn(&defending_wave, pools);
        }
        attackers.resolve_damage_taken(pools, random);
        defenders.resolve_damage_taken(pools, random);
        attackers.resolve_shield_loss(pools, random);
        defenders.resolve_shield_loss(pools, random);
    }
    attackers.awaken_deity(pools, random);
    defenders.awaken_deity(pools, random);
    attackers.summon_space_effects(pools, random, issued);
    defenders.summon_space_effects(pools, random, issued);
    attackers.check_last_minion_dies(pools);
    defenders.check_last_minion_dies(pools);
    attackers.summon_space_effects(pools, random, issued);
    defenders.summon_space_effects(pools, random, issued);
}

#[allow(clippy::too_many_arguments)]
fn trigger_rally(
    effect: RallyEffect,
    attackers: &mut Board,
    defenders: &mut Board,
    attacker: usize,
    defender: usize,
    pools: CombatPools<'_>,
    random: &mut TrialRandom,
    issued: &mut u16,
) {
    let templates = pools.templates;
    let attacker_static = pools.static_effects[usize::from(attackers.side_index)];
    match effect {
        RallyEffect::StripTauntAndReborn => {
            let target = &mut defenders.slots[defender];
            target.clear(Keyword::Taunt);
            target.clear(Keyword::Reborn);
            if attacker_static.season_15 {
                // Patch 37.2.2: Sin'dorei Straight Shot strips Taunt, Reborn, and Resilient only.
                target.clear(Keyword::Resilient);
            }
            target.set_taunt_stripped(true);
        }
        RallyEffect::GainTargetAttack { multiplier } => {
            let bonus = defenders.slots[defender]
                .attack
                .saturating_mul(i32::from(multiplier.get()));
            attackers.grant_stats(attacker, bonus, 0, templates);
        }
        RallyEffect::DamageTargetAndNeighbors { both_neighbors } => {
            let left = defender.checked_sub(1);
            let right = (defender + 1 < defenders.len()).then_some(defender + 1);
            let neighbors = match (left, right) {
                (Some(left), Some(right)) if !both_neighbors => {
                    [Some([left, right][random.choose(2) as usize]), None]
                }
                _ => [left, right],
            };
            for index in [Some(defender), neighbors[0], neighbors[1]]
                .into_iter()
                .flatten()
            {
                if attackers.strike(attacker, defenders, index, false, pools).0 {
                    attackers.slots[attacker].clear(Keyword::Venomous);
                }
            }
        }
        RallyEffect::GainAttack { attack } => {
            attackers.grant_stats(attacker, i32::from(attack), 0, templates);
        }
        RallyEffect::GainDivineShield => {
            attackers.grant_bonus_keyword(attacker, Keyword::DivineShield, templates, random);
        }
        RallyEffect::GainDivineShieldIfGoldenCount { min_golden } => {
            let allies = &attackers.slots[..attackers.len()];
            let qualifies = if attacker_static.season_15 {
                allies.iter().enumerate().any(|(idx, unit)| {
                    idx != attacker && !unit.is_dead() && unit.bit(ubits::GOLDEN)
                })
            } else {
                allies
                    .iter()
                    .filter(|unit| !unit.is_dead() && unit.bit(ubits::GOLDEN))
                    .count()
                    >= usize::from(min_golden.get())
            };
            if qualifies {
                attackers.grant_bonus_keyword(attacker, Keyword::DivineShield, templates, random);
            }
        }
        RallyEffect::GrantMurlocsVenomous { count } => {
            let mut candidates = [0_usize; MAX_BOARD_SIZE];
            let mut candidate_count = 0;
            for (index, unit) in attackers.slots[..attackers.len()].iter().enumerate() {
                if !unit.is_dead()
                    && index != attacker
                    && unit.is_tribe(Tribe::Murloc)
                    && !unit.has(Keyword::Venomous, templates)
                    && !unit.has(Keyword::Poisonous, templates)
                {
                    candidates[candidate_count] = index;
                    candidate_count += 1;
                }
            }
            let limit = usize::from(count.get()).min(candidate_count);
            if limit < candidate_count {
                for index in 0..limit {
                    let selected = index + random.choose((candidate_count - index) as u8) as usize;
                    candidates.swap(index, selected);
                }
            }
            for &index in &candidates[..limit] {
                attackers.grant_bonus_keyword(index, Keyword::Venomous, templates, random);
            }
        }
        RallyEffect::ImproveBloodGems { attack, health } => {
            attackers.improve_blood_gems(attack, health);
        }
        RallyEffect::PlayBloodGems {
            count,
            other_minions,
        } => {
            let gems = u32::from(count.get());
            for index in 0..attackers.len() {
                if (index != attacker) == other_minions {
                    attackers.play_blood_gem(index, gems, templates, random, 0);
                }
            }
        }
        RallyEffect::BuffOtherMinions { attack, health } => {
            let source_serial = attackers.slots[attacker].serial;
            attackers.buff_other_minions(
                source_serial,
                i32::from(attack),
                i32::from(health),
                templates,
            );
        }
        RallyEffect::SummonBats { count } => {
            for offset in 0..usize::from(count.get()) {
                attackers.insert(
                    (attacker + 1 + offset).min(attackers.len()),
                    Unit {
                        attack: 1,
                        reborn_attack: 1,
                        tribes: Tribe::Beast.bit(),
                        health: 1,
                        tier_and_dr_len: 1,
                        ..Unit::default()
                    },
                    pools,
                );
            }
        }
        RallyEffect::SummonTastyLobster { golden } => {
            let (attack, health) = if golden { (4, 2) } else { (2, 1) };
            let lobster_dr = attackers.slots[attacker].tpl(templates).rally_spawn;
            attackers.insert(
                (attacker + 1).min(attackers.len()),
                Unit {
                    attack,
                    reborn_attack: attack,
                    health,
                    tribes: Tribe::Beast.bit(),
                    tier_and_dr_len: (u8::from(lobster_dr.is_some()) << 3) | 3,
                    drs: [lobster_dr.map(|s| s.get() as u16).unwrap_or(0), 0],
                    ..Unit::default()
                },
                pools,
            );
        }
        RallyEffect::MightyDragonbreath { repeats } => {
            for _ in 0..repeats.get() {
                attackers.cast_combat_spell(CombatSpell::MightyDragonbreath, pools, random, true);
            }
        }
        RallyEffect::SummonAttackingGolem { multiplier } => {
            if attackers.len() < MAX_BOARD_SIZE && !defenders.slots[defender].is_dead() {
                let mult = i32::from(multiplier.get());
                let atk = attackers.slots[attacker].attack.max(0).saturating_mul(mult);
                let hp = attackers.slots[attacker].health.max(1).saturating_mul(mult);
                let golem = Unit {
                    attack: atk,
                    reborn_attack: atk,
                    health: hp,
                    tier_and_dr_len: 1,
                    ..Unit::default()
                };
                if let Some(golem_pos) = attackers.insert(attacker + 1, golem, pools) {
                    let defending = defenders.slots[defender];
                    attackers.strike(golem_pos, defenders, defender, true, pools);
                    let (retaliated, _) = defenders
                        .strike_with(defender, defending, attackers, golem_pos, false, pools);
                    if retaliated {
                        defenders.slots[defender].clear(Keyword::Venomous);
                    }
                }
            }
        }
        RallyEffect::BuffEachTribeAndImprove {
            step_attack,
            step_health,
            repeats,
            ..
        } => {
            let mut cur_atk = attackers.slots[attacker].mut_a;
            let mut cur_hp = i32::from(attackers.slots[attacker].mut_b);
            for _ in 0..repeats.get() {
                attackers.buff_random_per_distinct_tribe(cur_atk, cur_hp, None, templates, random);
                cur_atk = cur_atk.saturating_add(i32::from(step_attack));
                cur_hp = cur_hp.saturating_add(i32::from(step_health));
            }
            attackers.slots[attacker].mut_a = cur_atk;
            attackers.slots[attacker].mut_b = u16::try_from(cur_hp.max(0)).unwrap_or(u16::MAX);
        }
        RallyEffect::CastChefsChoiceOnRight { repeats } => {
            let right = attacker + 1;
            if right < attackers.len() && !attackers.slots[right].is_dead() {
                for _ in 0..repeats.get() {
                    if right >= attackers.len() || attackers.slots[right].is_dead() {
                        break;
                    }
                    attackers.cast_combat_spell(
                        CombatSpell::ChefsChoice { target: right },
                        pools,
                        random,
                        true,
                    );
                }
            }
        }
        RallyEffect::BuffDeity { attack, health } => {
            attackers.buff_deity_stats(attack, health, templates);
        }
        RallyEffect::MagnetizeVolumizer { count } => {
            attackers.magnetize_random_volumizer(
                Some(attacker),
                usize::from(count.get()),
                templates,
                random,
            );
        }
        RallyEffect::SummonAttackingWhelp { attack, health } => {
            let atk = i32::from(attack).saturating_add(attackers.whelp_bonus.0);
            let hp = i32::from(health).saturating_add(attackers.whelp_bonus.1);
            let mut whelp = Unit {
                attack: atk,
                reborn_attack: atk,
                health: hp,
                tier_and_dr_len: 1,
                tribes: Tribe::Dragon.bit(),
                template: TPL_WHELP,
                ..Unit::default()
            };
            whelp.queue_attacks(1, issued);
            attackers.insert((attacker + 1).min(attackers.len()), whelp, pools);
        }
        RallyEffect::TriggerLeftmostDeathrattle { repeats } => {
            let base_repeats = attackers.deathrattle_repeats(attacker_static, templates);
            let empty_wave = DeathWave::default();
            for _ in 0..repeats.get() {
                if let Some((pos, carrier)) = attackers.slots[..attackers.len()]
                    .iter()
                    .enumerate()
                    .find(|&(pos, u)| pos != attacker && !u.is_dead() && u.has_any_deathrattle())
                    .map(|(pos, &u)| (pos, u))
                {
                    attackers.trigger_unit_deathrattles(
                        carrier,
                        pos + 1,
                        defenders,
                        &empty_wave,
                        pools,
                        base_repeats,
                        random,
                        issued,
                    );
                }
                if attacker_static.macaw_portrait
                    && let Some(bc_pos) = attackers.slots[..attackers.len()]
                        .iter()
                        .position(|u| !u.is_dead() && u.tpl(templates).has_battlecry)
                {
                    attackers.trigger_unit_battlecry(bc_pos, pools, random);
                }
            }
        }
        RallyEffect::TriggerRightmostBattlecryAndDeathrattle { repeats } => {
            let base_repeats = attackers.deathrattle_repeats(attacker_static, templates);
            let empty_wave = DeathWave::default();
            for _ in 0..repeats.get() {
                if let Some(bc_pos) = attackers.slots[..attackers.len()]
                    .iter()
                    .rposition(|u| !u.is_dead() && u.tpl(templates).has_battlecry)
                {
                    attackers.trigger_unit_battlecry(bc_pos, pools, random);
                }
                if let Some((pos, carrier)) = attackers.slots[..attackers.len()]
                    .iter()
                    .enumerate()
                    .rev()
                    .find(|&(pos, u)| pos != attacker && !u.is_dead() && u.has_any_deathrattle())
                    .map(|(pos, &u)| (pos, u))
                {
                    attackers.trigger_unit_deathrattles(
                        carrier,
                        pos + 1,
                        defenders,
                        &empty_wave,
                        pools,
                        base_repeats,
                        random,
                        issued,
                    );
                }
            }
        }
        RallyEffect::GainHandCards { count } => {
            for _ in 0..count.get() {
                attackers.trigger_non_minion_hand_add(templates);
            }
        }
        RallyEffect::GainLockbox => {
            attackers.trigger_lockbox_gain(templates);
        }
        RallyEffect::GainRandomChromadrake { count } => {
            attackers.gain_random_chromadrake(count.get(), pools, random);
        }
        RallyEffect::GainRandomTier6 { count } => {
            attackers.gain_random_tier6(count.get(), pools, random);
        }
        RallyEffect::GainMostCommonTribe { count } => {
            attackers.gain_most_common_tribe(count.get(), pools, random);
        }
        RallyEffect::ImproveTavernSpells { attack, health } => {
            attackers.improve_tavern_spells(attack, health);
        }
        RallyEffect::BuffBeastAttackAndGrantRally { attack } => {
            for pos in 0..attackers.len() {
                if pos != attacker
                    && !attackers.slots[pos].is_dead()
                    && attackers.slots[pos].is_tribe(Tribe::Beast)
                {
                    attackers.grant_stats(pos, i32::from(attack), 0, templates);
                    attackers.slots[pos].extra_rally_atk =
                        attackers.slots[pos].extra_rally_atk.saturating_add(attack);
                }
            }
        }
        RallyEffect::GrantOtherDivineShield { count } => {
            let mut candidates = [0_usize; MAX_BOARD_SIZE];
            let mut total = 0;
            for (pos, unit) in attackers.slots[..attackers.len()].iter().enumerate() {
                if pos != attacker && !unit.is_dead() && !unit.has(Keyword::DivineShield, templates)
                {
                    candidates[total] = pos;
                    total += 1;
                }
            }
            let picks = total.min(usize::from(count.get()));
            for pick in 0..picks {
                let choice = pick + usize::from(random.choose((total - pick) as u8));
                candidates.swap(pick, choice);
                attackers.grant_bonus_keyword(
                    candidates[pick],
                    Keyword::DivineShield,
                    templates,
                    random,
                );
            }
        }
        RallyEffect::MultiplyOwnStats { multiplier, .. } => {
            if attackers.slots[attacker].mut_b > 0 {
                attackers.slots[attacker].mut_b -= 1;
                let unit = attackers.slots[attacker];
                let factor = i32::from(multiplier.get() - 1);
                let atk_gain = unit.attack.max(0).saturating_mul(factor);
                let hp_gain = unit.health.max(0).saturating_mul(factor);
                attackers.grant_stats(attacker, atk_gain, hp_gain, templates);
            }
        }
        RallyEffect::SummonBeetles {
            count,
            buff_attack,
            buff_health,
        } => {
            if buff_attack > 0 || buff_health > 0 {
                attackers.improve_beetles(buff_attack, buff_health, templates);
            }
            let mut spawned = 0_usize;
            for _ in 0..count.get() {
                let beetle = attackers.make_beetle(false);
                if attackers
                    .insert((attacker + 1 + spawned).min(attackers.len()), beetle, pools)
                    .is_some()
                {
                    spawned += 1;
                }
            }
        }
        RallyEffect::NoOp => {}
    }
}

fn trigger_defend_secrets(
    defenders: &mut Board,
    defender: usize,
    pools: CombatPools<'_>,
    random: &mut TrialRandom,
) {
    if defenders.secrets_len == 0 || defender >= defenders.len() {
        return;
    }
    let templates = pools.templates;
    let mut idx = 0_usize;
    while idx < usize::from(defenders.secrets_len) {
        let Some(secret) = defenders.secrets[idx] else {
            idx += 1;
            continue;
        };
        let triggered = match secret {
            CombatSecret::VenomstrikeTrap { reborn } if defenders.len() < MAX_BOARD_SIZE => {
                let flags =
                    Keyword::Poisonous.bit() | if reborn { Keyword::Reborn.bit() } else { 0 };
                let mut cobra = Unit {
                    attack: 2,
                    reborn_attack: 2,
                    health: 3,
                    tier_and_dr_len: 1,
                    tribes: Tribe::Beast.bit(),
                    ..Unit::default()
                };
                cobra.set_flags(flags);
                cobra.set_initial_flags(flags);
                defenders.insert(defenders.len(), cobra, pools).is_some()
            }
            CombatSecret::SnakeTrap if defenders.len() < MAX_BOARD_SIZE => {
                let mut summoned_any = false;
                for _ in 0..3 {
                    if defenders.len() >= MAX_BOARD_SIZE {
                        break;
                    }
                    let snake = Unit {
                        attack: 1,
                        reborn_attack: 1,
                        health: 1,
                        tier_and_dr_len: 1,
                        tribes: Tribe::Beast.bit(),
                        ..Unit::default()
                    };
                    if defenders.insert(defenders.len(), snake, pools).is_some() {
                        summoned_any = true;
                    }
                }
                summoned_any
            }
            CombatSecret::PackTactics if defenders.len() < MAX_BOARD_SIZE => {
                let mut copy = defenders.slots[defender];
                copy.serial = 0;
                copy.killed_by = 0;
                copy.set_bit(ubits::KILLED_BY_ATTACK, false);
                copy.pending_attacks = 0;
                copy.reaction_order = 0;
                copy.damage = 0;
                copy.attack = 3;
                copy.health = 3;
                defenders
                    .insert((defender + 1).min(defenders.len()), copy, pools)
                    .is_some()
            }
            CombatSecret::SplittingImage if defenders.len() < MAX_BOARD_SIZE => {
                let mut copy = defenders.slots[defender];
                copy.serial = 0;
                copy.killed_by = 0;
                copy.set_bit(ubits::KILLED_BY_ATTACK, false);
                copy.pending_attacks = 0;
                copy.reaction_order = 0;
                defenders
                    .insert((defender + 1).min(defenders.len()), copy, pools)
                    .is_some()
            }
            CombatSecret::AutodefenseMatrix { hits }
                if !defenders.slots[defender].is_dead()
                    && (!defenders.slots[defender].has(Keyword::DivineShield, templates)
                        || defenders.slots[defender].shield_hits() < hits) =>
            {
                if !defenders.slots[defender].has(Keyword::DivineShield, templates) {
                    defenders.grant_bonus_keyword(
                        defender,
                        Keyword::DivineShield,
                        templates,
                        random,
                    );
                }
                let next_hits = defenders.slots[defender].shield_hits().max(hits);
                defenders.slots[defender].set_shield_hits(next_hits);
                true
            }
            _ => false,
        };
        if triggered {
            let len = usize::from(defenders.secrets_len);
            defenders.secrets.copy_within(idx + 1..len, idx);
            defenders.secrets[len - 1] = None;
            defenders.secrets_len -= 1;
        } else {
            idx += 1;
        }
    }
}

#[inline(always)]
fn attack_hit(target: &mut Unit, mut source: Unit, templates: &[UnitTemplate]) -> (bool, i32) {
    source.attack = resilient_damage(*target, source.attack, templates);
    hit(target, source, templates)
}

#[inline(always)]
fn resilient_damage(target: Unit, attack: i32, templates: &[UnitTemplate]) -> i32 {
    if attack > 0 && target.has(Keyword::Resilient, templates) {
        attack / 2 + attack % 2
    } else {
        attack
    }
}

#[inline(always)]
fn hit(target: &mut Unit, source: Unit, templates: &[UnitTemplate]) -> (bool, i32) {
    if source.attack <= 0 {
        return (false, 0);
    }
    let health_before = target.health;
    if !deal_damage(target, source.attack, source.serial, templates) {
        return (false, 0);
    }
    if source.has(Keyword::Poisonous, templates) || source.has(Keyword::Venomous, templates) {
        target.set_bit(ubits::LETHAL_HIT, true);
        target.killed_by = source.serial;
    }
    let excess = source.attack.saturating_sub(health_before).max(0);
    (true, excess)
}

#[inline(always)]
fn deal_damage(target: &mut Unit, damage: i32, source: u16, templates: &[UnitTemplate]) -> bool {
    if damage == 0 || target.is_dead() {
        return false;
    }
    if target.has(Keyword::DivineShield, templates) {
        let hits = target.shield_hits();
        if hits <= 1 {
            target.clear(Keyword::DivineShield);
            target.set_bit(ubits::SHIELD_LOST, true);
        } else {
            target.set_shield_hits(hits - 1);
        }
        return false;
    }
    target.health = target.health.saturating_sub(damage);
    target.damage = target.damage.saturating_add(damage);
    target.took_damage_events = target.took_damage_events.saturating_add(1);
    if target.health <= 0 {
        target.killed_by = source;
    }
    true
}
