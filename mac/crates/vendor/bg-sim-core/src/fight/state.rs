use crate::{
    Avenge, BattlecryEffect, BloodGem, CombatAura, CombatEffects, CombatSecret, CombatStatDoubler,
    Deathrattle, Deity, DeityKind, EternalKnight, FragrantPhylactery, GrantedDeathrattleKind,
    InHandStartOfCombat, Keyword, MAX_BOARD_SIZE, MAX_SIDE_START_EFFECTS, Minion,
    OnAllyStatGainEffect, OnBattlecryEffect, OnBloodGemEffect, OnFriendlyAttackEffect,
    OnFriendlyDeathEffect, OnFriendlyKillEffect, OnFriendlyTauntAttackedEffect, OnHandAddEffect,
    OnLoseShieldEffect, OnRebornEffect, OnSelfKillEffect, OnSummonEffect, OnTakeDamageEffect,
    OnTavernSpellEffect, RallyEffect, SanlaynScribe, SideAvenge, SideStartEffect, SpaceSummon,
    StartOfCombat, StartOfCombatRule, StartPhase, Tribe,
};
use anyhow::Result;
use std::num::{NonZeroI32, NonZeroU16, NonZeroUsize};

use super::{MAX_HAND_SIZE, Spawn};

pub(super) const NO_SLOT: u8 = u8::MAX;
pub(super) const MAX_UNIT_DEATHRATTLES: usize = 12;

pub(super) const TPL_BEETLE: u16 = 1;
pub(super) const TPL_WHELP: u16 = 2;
pub(super) const TPL_SKY_PIRATE: u16 = 3;
pub(super) const TPL_AUTOMATON: u16 = 4;
pub(super) const TPL_AUTOMATON_GOLDEN: u16 = 5;
pub(super) const TPL_VOLUMIZER: u16 = 6;
pub(super) const TPL_CHROMADRAKE: u16 = 7;
pub(super) const TPL_ETERNAL_KNIGHT: u16 = 8;
pub(super) const TPL_ETERNAL_KNIGHT_GOLDEN: u16 = 9;
pub(super) const TPL_GOLDEN_FISH: u16 = 10;

pub(super) mod hooks {
    pub(crate) const FRIENDLY_ATTACK: u32 = 1 << 0;
    pub(crate) const FRIENDLY_DEATH: u32 = 1 << 1;
    pub(crate) const SUMMON: u32 = 1 << 2;
    pub(crate) const REBORN: u32 = 1 << 3;
    pub(crate) const LOSE_SHIELD: u32 = 1 << 4;
    pub(crate) const TAKE_DAMAGE: u32 = 1 << 5;
    pub(crate) const FRIENDLY_KILL: u32 = 1 << 6;
    pub(crate) const ALLY_STAT_GAIN: u32 = 1 << 7;
    pub(crate) const TAUNT_ATTACKED: u32 = 1 << 8;
    pub(crate) const CARD_ADDED: u32 = 1 << 9;
    pub(crate) const TAVERN_SPELL_CAST: u32 = 1 << 10;
    pub(crate) const AVENGE: u32 = 1 << 11;
    pub(crate) const DEMON_DAMAGE: u32 = 1 << 12;
    pub(crate) const FISH_COPIES: u32 = 1 << 13;
    pub(crate) const STAT_DOUBLER: u32 = 1 << 14;
    pub(crate) const DEATHRATTLE_SCALING: u32 = 1 << 15;
    pub(crate) const EXTRA_DEATHRATTLE: u32 = 1 << 16;
    pub(crate) const BATTLECRY_LISTENER: u32 = 1 << 17;
    pub(crate) const SPELL_AURA_OR_EXTRA: u32 = 1 << 18;
    pub(crate) const AUTOMATON: u32 = 1 << 19;
    pub(crate) const VOLUMIZER: u32 = 1 << 20;
    pub(crate) const WHELP: u32 = 1 << 21;
    pub(crate) const FLIGHTY_SCOUT: u32 = 1 << 22;
    pub(crate) const ETERNAL_KNIGHT: u32 = 1 << 23;
    pub(crate) const SCRAPSMITH: u32 = 1 << 24;
    pub(crate) const SANLAYN: u32 = 1 << 25;
    pub(crate) const ATTACKED: u32 = 1 << 26;
    pub(crate) const EXCESS_SUMMON: u32 = 1 << 27;
    pub(crate) const SHIELD_PREVENTED_DAMAGE: u32 = 1 << 28;
    pub(crate) const BONUS_KEYWORD_GAINED: u32 = 1 << 29;
    pub(crate) const COMBAT_MISSION: u32 = 1 << 30;
    pub(crate) const OTHER_TRIBE_ATTACK_AURA: u32 = 1 << 31;
}

#[derive(Clone, Copy, Default)]
pub(super) struct UnitTemplate {
    pub(super) base_attack: i32,
    pub(super) base_health: i32,
    pub(super) base_flags: u16,
    pub(super) base_dr: u16,
    pub(super) golden_slot: Option<NonZeroU16>,
    pub(super) avenge: Option<Avenge>,
    pub(super) rally: Option<RallyEffect>,
    pub(super) rally_spawn: Option<NonZeroUsize>,
    pub(super) start_of_combat: Option<StartOfCombat>,
    pub(super) start_of_combat_rule: Option<StartOfCombatRule>,
    pub(super) extra_start_of_combat_rule: Option<StartOfCombatRule>,
    pub(super) on_reborn: Option<OnRebornEffect>,
    pub(super) on_summon: Option<OnSummonEffect>,
    pub(super) on_friendly_attack: Option<OnFriendlyAttackEffect>,
    pub(super) on_attacked: Option<crate::OnAttackedEffect>,
    pub(super) combat_mission: Option<crate::CombatMission>,
    pub(super) on_bonus_keyword_gained: Option<crate::OnBonusKeywordGainedEffect>,
    pub(super) on_excess_summon: Option<crate::OnExcessSummonEffect>,
    pub(super) on_friendly_death: Option<OnFriendlyDeathEffect>,
    pub(super) on_lose_shield: Option<OnLoseShieldEffect>,
    pub(super) shield_prevented_attack_mult: u8,
    pub(super) on_take_damage: Option<OnTakeDamageEffect>,
    pub(super) on_friendly_kill: Option<OnFriendlyKillEffect>,
    pub(super) on_ally_stat_gain: Option<OnAllyStatGainEffect>,
    pub(super) on_friendly_taunt_attacked: Option<OnFriendlyTauntAttackedEffect>,
    pub(super) on_card_added_to_hand: Option<OnHandAddEffect>,
    pub(super) on_battlecry_triggered: Option<OnBattlecryEffect>,
    pub(super) on_tavern_spell_cast: Option<OnTavernSpellEffect>,
    pub(super) on_self_kill: Option<OnSelfKillEffect>,
    pub(super) combat_stat_doubler: Option<CombatStatDoubler>,
    pub(super) tavern_spell_aura: (u16, u16),
    pub(super) targeted_spell_extra_casts: u8,
    pub(super) tavern_spell_scaling: Option<(u16, u16)>,
    pub(super) extra_rally: Option<RallyEffect>,
    pub(super) deathrattle_scaling: Option<(u16, u16)>,
    pub(super) deathrattle_warband_scaling: Option<(u16, u16)>,
    pub(super) other_tribe_attack_aura: Option<(Tribe, u16)>,
    pub(super) deathrattle_extra_triggers: u8,
    pub(super) excess_damage_cleave: u8,
    pub(super) battlecry_extra_triggers: u8,
    pub(super) spell_extra_casts: u8,
    pub(super) remembered_elements: u8,
    pub(super) eternal_knight: Option<EternalKnight>,
    pub(super) sanlayn_scribe: Option<SanlaynScribe>,
    pub(super) on_blood_gem_effect: Option<OnBloodGemEffect>,
    pub(super) battlecry_effect: Option<BattlecryEffect>,
    pub(super) in_hand_soc: Option<InHandStartOfCombat>,
    pub(super) on_blood_gem: u8,
    pub(super) on_demon_damage: u8,
    pub(super) fish_copies: u8,
    pub(super) hooks: u32,
    pub(super) was_golden: bool,
    pub(super) is_beetle: bool,
    pub(super) is_whelp: bool,
    pub(super) is_sky_pirate: bool,
    pub(super) is_fishbait: bool,
    pub(super) cannot_be_salvaged: bool,
    pub(super) has_battlecry: bool,
    pub(super) is_scrapsmith: bool,
    pub(super) is_automaton: bool,
    pub(super) is_volumizer: bool,
    pub(super) is_buddy: bool,
    pub(super) is_flighty_scout: bool,
    pub(super) is_brann: bool,
    pub(super) is_magnetic: bool,
    pub(super) taunt_while_shielded: bool,
}

impl UnitTemplate {
    pub(super) fn finalize_hooks(&mut self) {
        let mut h = 0_u32;
        if self.on_friendly_attack.is_some() {
            h |= hooks::FRIENDLY_ATTACK;
        }
        if self.combat_mission.is_some() {
            h |= hooks::COMBAT_MISSION;
        }
        if self.on_attacked.is_some() {
            h |= hooks::ATTACKED;
        }
        if self.on_bonus_keyword_gained.is_some() {
            h |= hooks::BONUS_KEYWORD_GAINED;
        }
        if self.on_excess_summon.is_some() {
            h |= hooks::EXCESS_SUMMON;
        }
        if self.on_friendly_death.is_some() {
            h |= hooks::FRIENDLY_DEATH;
        }
        if self.on_summon.is_some() {
            h |= hooks::SUMMON;
        }
        if self.on_reborn.is_some() {
            h |= hooks::REBORN;
        }
        if self.shield_prevented_attack_mult > 0 {
            h |= hooks::SHIELD_PREVENTED_DAMAGE;
        }
        if self.on_lose_shield.is_some() {
            h |= hooks::LOSE_SHIELD;
        }
        if self.on_take_damage.is_some() {
            h |= hooks::TAKE_DAMAGE;
        }
        if self.on_friendly_kill.is_some() {
            h |= hooks::FRIENDLY_KILL;
        }
        if self.on_ally_stat_gain.is_some() {
            h |= hooks::ALLY_STAT_GAIN;
        }
        if self.on_friendly_taunt_attacked.is_some() {
            h |= hooks::TAUNT_ATTACKED;
        }
        if self.on_card_added_to_hand.is_some() {
            h |= hooks::CARD_ADDED;
        }
        if self.on_tavern_spell_cast.is_some() || self.tavern_spell_scaling.is_some() {
            h |= hooks::TAVERN_SPELL_CAST;
        }
        if self.avenge.is_some() {
            h |= hooks::AVENGE;
        }
        if self.on_demon_damage > 0 {
            h |= hooks::DEMON_DAMAGE;
        }
        if self.fish_copies > 0 {
            h |= hooks::FISH_COPIES;
        }
        if self.combat_stat_doubler.is_some() {
            h |= hooks::STAT_DOUBLER;
        }
        if self.deathrattle_scaling.is_some() || self.deathrattle_warband_scaling.is_some() {
            h |= hooks::DEATHRATTLE_SCALING;
        }
        if self.other_tribe_attack_aura.is_some() {
            h |= hooks::OTHER_TRIBE_ATTACK_AURA;
        }
        if self.deathrattle_extra_triggers > 0 {
            h |= hooks::EXTRA_DEATHRATTLE;
        }
        if self.on_battlecry_triggered.is_some() || self.battlecry_extra_triggers > 0 {
            h |= hooks::BATTLECRY_LISTENER;
        }
        if self.spell_extra_casts > 0
            || self.targeted_spell_extra_casts > 0
            || self.tavern_spell_aura != (0, 0)
        {
            h |= hooks::SPELL_AURA_OR_EXTRA;
        }
        if self.is_automaton {
            h |= hooks::AUTOMATON;
        }
        if self.is_volumizer {
            h |= hooks::VOLUMIZER;
        }
        if self.is_whelp {
            h |= hooks::WHELP;
        }
        if self.is_flighty_scout {
            h |= hooks::FLIGHTY_SCOUT;
        }
        if self.eternal_knight.is_some() {
            h |= hooks::ETERNAL_KNIGHT;
        }
        if self.is_scrapsmith {
            h |= hooks::SCRAPSMITH;
        }
        if self.sanlayn_scribe.is_some() {
            h |= hooks::SANLAYN;
        }
        self.hooks = h;
    }

    pub(super) fn default_table() -> Vec<Self> {
        let mut list = vec![Self::default(); 11];
        list[usize::from(TPL_BEETLE)].is_beetle = true;
        list[usize::from(TPL_WHELP)].is_whelp = true;
        list[usize::from(TPL_SKY_PIRATE)].is_sky_pirate = true;
        list[usize::from(TPL_AUTOMATON)].is_automaton = true;
        list[usize::from(TPL_AUTOMATON_GOLDEN)].is_automaton = true;
        list[usize::from(TPL_AUTOMATON_GOLDEN)].was_golden = true;
        list[usize::from(TPL_VOLUMIZER)].is_volumizer = true;
        list[usize::from(TPL_VOLUMIZER)].is_magnetic = true;
        list[usize::from(TPL_CHROMADRAKE)].has_battlecry = true;
        list[usize::from(TPL_ETERNAL_KNIGHT)].eternal_knight = Some(EternalKnight::default());
        list[usize::from(TPL_ETERNAL_KNIGHT_GOLDEN)].eternal_knight = Some(EternalKnight {
            golden: true,
            ..EternalKnight::default()
        });
        list[usize::from(TPL_ETERNAL_KNIGHT_GOLDEN)].was_golden = true;
        list[usize::from(TPL_GOLDEN_FISH)].fish_copies = 2;
        list[usize::from(TPL_GOLDEN_FISH)].was_golden = true;
        for tpl in &mut list {
            tpl.finalize_hooks();
        }
        list
    }
}

pub(super) fn default_granted_drs() -> Vec<GrantedDeathrattleKind> {
    vec![
        GrantedDeathrattleKind::NoOp,
        GrantedDeathrattleKind::FlourishingFrostling,
        GrantedDeathrattleKind::SkyPirateFromOwnAttack,
        GrantedDeathrattleKind::SummonAutomaton { golden: false },
        GrantedDeathrattleKind::SummonAutomaton { golden: true },
        GrantedDeathrattleKind::SummonScallywag { golden: false },
        GrantedDeathrattleKind::SummonScallywag { golden: true },
        GrantedDeathrattleKind::SkyPirate { golden: false },
        GrantedDeathrattleKind::SkyPirate { golden: true },
        GrantedDeathrattleKind::Leapfrogger {
            attack: 1,
            health: 1,
        },
        GrantedDeathrattleKind::Leapfrogger {
            attack: 2,
            health: 2,
        },
        GrantedDeathrattleKind::SummonNightmare { golden: false },
        GrantedDeathrattleKind::SummonNightmare { golden: true },
        GrantedDeathrattleKind::GrantNightmare { golden: false },
        GrantedDeathrattleKind::GrantNightmare { golden: true },
        GrantedDeathrattleKind::Replicator { golden: false },
        GrantedDeathrattleKind::Replicator { golden: true },
    ]
}

pub(super) fn register_granted_dr(
    table: &mut Vec<GrantedDeathrattleKind>,
    kind: GrantedDeathrattleKind,
) -> u8 {
    if let Some(pos) = table.iter().position(|k| *k == kind) {
        return (pos + 1) as u8;
    }
    if table.len() < 254 {
        table.push(kind);
        table.len() as u8
    } else {
        0
    }
}

pub(super) fn find_granted_dr_id(
    table: &[GrantedDeathrattleKind],
    kind: GrantedDeathrattleKind,
) -> u8 {
    table
        .iter()
        .position(|k| *k == kind)
        .map_or(0, |pos| (pos + 1) as u8)
}

#[derive(Clone, Default)]
pub(super) struct StaticEffects {
    pub(super) season_15: bool,
    pub(super) combat_aura: CombatAura,
    pub(super) start_effects: [Option<SideStartEffect>; MAX_SIDE_START_EFFECTS],
    pub(super) start_effect_phases: [Option<StartPhase>; MAX_SIDE_START_EFFECTS],
    pub(super) start_effects_len: u8,
    pub(super) side_avenges: [Option<SideAvenge>; 6],
    pub(super) side_avenge_len: u8,
    pub(super) fragrant_phylactery: Option<FragrantPhylactery>,
    pub(super) tentacular: Option<NonZeroI32>,
    pub(super) extra_deathrattle_triggers: u8,
    pub(super) extra_battlecry_triggers: u8,
    pub(super) extra_rally_triggers: u8,
    pub(super) attack_per_kill: u16,
    pub(super) sprout: bool,
    pub(super) slamma_sticker_count: u8,
    pub(super) lionfish_portrait_count: u8,
    pub(super) jar_o_gems_count: u8,
    pub(super) soc_extra_triggers: u8,
    pub(super) first_soc_extra_triggers: u8,
    pub(super) overflow_attack_buff: u16,
    pub(super) mama_bear_beasts: u16,
    pub(super) bassgill_portrait: bool,
    pub(super) blingtron_sunglasses: bool,
    pub(super) tumbling_disaster_avenge_stacks: u8,
    pub(super) first_death_share_stats: u8,
    pub(super) blood_golem_sticker: bool,
    pub(super) eternal_portrait_undead_buff: (u16, u16),
    pub(super) ritual_dagger: bool,
    pub(super) scrapsmith_portrait: bool,
    pub(super) sthara_sticker: bool,
    pub(super) boom_controller: bool,
    pub(super) evil_experiment: bool,
    pub(super) blood_amulet_count: u8,
    pub(super) thornspike_pauldron_count: u8,
    pub(super) unholy_sanctum_bonus: (u16, u16),
    pub(super) trusty_crowbar_buff: u16,
    pub(super) dragon_skull_buff: u16,
    pub(super) kibble_stacks: u8,
    pub(super) ceremonial_sword_attack: u16,
    pub(super) deathwhisper_sticker_bonus: (u16, u16),
    pub(super) bewitched_ribbon_bonus: (u16, u16),
    pub(super) dragons_battlecry_extra: u8,
    pub(super) kaboom_bot_bonus: u16,
    pub(super) impulsive_adjacent: bool,
    pub(super) bristlebach_portrait: bool,
    pub(super) macaw_portrait: bool,
    pub(super) fang_anklet_stacks: u8,
    pub(super) hero_power_extra_triggers: u8,
    pub(super) tavern_spell_extra_casts: u8,
    pub(super) czarina_gives_health: bool,
    pub(super) mindslasher_adjacent: bool,
    pub(super) comfy_coffin_undead_attack: u16,
    pub(super) miniature_ship_bonus: (u16, u16),
    pub(super) wizards_pipe_bonus: (u16, u16),
    pub(super) corrupted_baton_bonus: (u16, u16),
    pub(super) bluegill_flippers_bonus: (u16, u16),
    pub(super) flighty_portrait_bonus: (u16, u16),
    pub(super) lorewalker_scroll_bonus: (u16, u16),
    pub(super) tiger_carving_bonus: (u16, u16),
    pub(super) belcher_portrait_bonus: (u16, u16),
    pub(super) lovely_locket: bool,
    pub(super) eye_of_dalaran: bool,
    pub(super) all_tribes_for_typeless: bool,
    pub(super) all_tribes_for_buddies: bool,
    pub(super) bronzebeard_portrait: bool,
}

impl StaticEffects {
    pub(super) fn from_combat_effects(effects: &CombatEffects) -> Self {
        Self {
            season_15: effects.season_15,
            combat_aura: effects.combat_aura,
            start_effects: effects.start_effects,
            start_effect_phases: effects.start_effect_phases,
            start_effects_len: effects.start_effects_len,
            side_avenges: effects.side_avenges,
            side_avenge_len: effects.side_avenge_len,
            fragrant_phylactery: effects.fragrant_phylactery,
            tentacular: effects.tentacular,
            extra_deathrattle_triggers: effects.extra_deathrattle_triggers,
            extra_battlecry_triggers: effects.extra_battlecry_triggers,
            extra_rally_triggers: effects.extra_rally_triggers,
            attack_per_kill: effects.attack_per_kill,
            sprout: effects.sprout,
            slamma_sticker_count: effects.slamma_sticker_count,
            lionfish_portrait_count: effects.lionfish_portrait_count,
            jar_o_gems_count: effects.jar_o_gems_count,
            soc_extra_triggers: effects.soc_extra_triggers,
            first_soc_extra_triggers: effects.first_soc_extra_triggers,
            overflow_attack_buff: effects.overflow_attack_buff,
            mama_bear_beasts: effects.mama_bear_beasts,
            bassgill_portrait: effects.bassgill_portrait,
            blingtron_sunglasses: effects.blingtron_sunglasses,
            tumbling_disaster_avenge_stacks: effects.tumbling_disaster_avenge_stacks,
            first_death_share_stats: effects.first_death_share_stats,
            blood_golem_sticker: effects.blood_golem_sticker,
            eternal_portrait_undead_buff: effects.eternal_portrait_undead_buff,
            ritual_dagger: effects.ritual_dagger,
            scrapsmith_portrait: effects.scrapsmith_portrait,
            sthara_sticker: effects.sthara_sticker,
            boom_controller: effects.boom_controller,
            evil_experiment: effects.evil_experiment,
            blood_amulet_count: effects.blood_amulet_count,
            thornspike_pauldron_count: effects.thornspike_pauldron_count,
            unholy_sanctum_bonus: effects.unholy_sanctum_bonus,
            trusty_crowbar_buff: effects.trusty_crowbar_buff,
            dragon_skull_buff: effects.dragon_skull_buff,
            kibble_stacks: effects.kibble_stacks,
            ceremonial_sword_attack: effects.ceremonial_sword_attack,
            deathwhisper_sticker_bonus: effects.deathwhisper_sticker_bonus,
            bewitched_ribbon_bonus: effects.bewitched_ribbon_bonus,
            dragons_battlecry_extra: effects.dragons_battlecry_extra,
            kaboom_bot_bonus: effects.kaboom_bot_bonus,
            impulsive_adjacent: effects.impulsive_adjacent,
            bristlebach_portrait: effects.bristlebach_portrait,
            macaw_portrait: effects.macaw_portrait,
            fang_anklet_stacks: effects.fang_anklet_stacks,
            hero_power_extra_triggers: effects.hero_power_extra_triggers,
            tavern_spell_extra_casts: effects.tavern_spell_extra_casts,
            czarina_gives_health: effects.czarina_gives_health,
            mindslasher_adjacent: effects.mindslasher_adjacent,
            comfy_coffin_undead_attack: effects.comfy_coffin_undead_attack,
            miniature_ship_bonus: effects.miniature_ship_bonus,
            wizards_pipe_bonus: effects.wizards_pipe_bonus,
            corrupted_baton_bonus: effects.corrupted_baton_bonus,
            bluegill_flippers_bonus: effects.bluegill_flippers_bonus,
            flighty_portrait_bonus: effects.flighty_portrait_bonus,
            lorewalker_scroll_bonus: effects.lorewalker_scroll_bonus,
            tiger_carving_bonus: effects.tiger_carving_bonus,
            belcher_portrait_bonus: effects.belcher_portrait_bonus,
            lovely_locket: effects.lovely_locket,
            eye_of_dalaran: effects.eye_of_dalaran,
            all_tribes_for_typeless: effects.all_tribes_for_typeless,
            all_tribes_for_buddies: effects.all_tribes_for_buddies,
            bronzebeard_portrait: effects.bronzebeard_portrait,
        }
    }

    pub(super) fn start_phase_at(&self, idx: usize) -> StartPhase {
        self.start_effect_phases
            .get(idx)
            .copied()
            .flatten()
            .or_else(|| {
                self.start_effects
                    .get(idx)
                    .copied()
                    .flatten()
                    .map(SideStartEffect::phase)
            })
            .unwrap_or(StartPhase::Trinket)
    }
}

pub(super) mod ubits {
    pub(crate) const FLAGS_MASK: u32 = 0x7FF; // bits 0..11
    pub(crate) const INIT_SHIFT: u32 = 11; // bits 11..22
    pub(crate) const GOLDEN: u32 = 1 << 22;
    pub(crate) const LETHAL_HIT: u32 = 1 << 23;
    pub(crate) const SHIELD_LOST: u32 = 1 << 24;
    pub(crate) const VENOMOUS_LOST: u32 = 1 << 25;
    pub(crate) const KILLED_BY_ATTACK: u32 = 1 << 26;
    pub(crate) const RECEIVED_ECLIPSION: u32 = 1 << 27;
    pub(crate) const FRAGRANT_PHYLACTERY: u32 = 1 << 28;
    pub(crate) const SOC_CONSUMED: u32 = 1 << 29;
    pub(crate) const SHIELD_AT_6_ATTACK: u32 = 1 << 30;
    pub(crate) const IN_HAND_SOC_CONSUMED: u32 = 1 << 31;
}

/// Compact 64-byte runtime unit stored inline in `Board` slots, hand, and side pool.
#[derive(Clone, Copy)]
pub(crate) struct Unit {
    pub(super) attack: i32,
    pub(super) health: i32,
    pub(super) reborn_attack: i32,
    pub(super) damage: i32,
    pub(super) blood_gem_atk: i32,
    pub(super) blood_gem_hp: i32,
    pub(super) mut_a: i32,
    pub(super) bits: u32,
    pub(super) drs: [u16; 2],
    pub(super) template: u16,
    pub(super) tribes: u16,
    pub(super) serial: u16,
    pub(super) killed_by: u16,
    pub(super) reaction_order: u16,
    pub(super) pending_attacks: u16,
    pub(super) mut_b: u16,
    pub(super) extra_rally_atk: u16,
    pub(super) granted_drs: [u8; 2],
    pub(super) salvage_slots: [u8; 2],
    pub(super) tier_and_dr_len: u8,
    pub(super) deaths_since_avenge: u8,
    pub(super) took_damage_events: u8,
    pub(super) shield_hits: u8,
    pub(super) dr_overflow_slot: u8,
    pub(super) meta_packed: u8,
    pub(super) leapfrogger_normal: u8,
    pub(super) leapfrogger_golden: u8,
}

impl Default for Unit {
    fn default() -> Self {
        Self {
            attack: 0,
            health: 0,
            reborn_attack: 0,
            damage: 0,
            blood_gem_atk: 0,
            blood_gem_hp: 0,
            mut_a: 0,
            bits: 0,
            drs: [0; 2],
            template: 0,
            tribes: 0,
            serial: 0,
            killed_by: 0,
            reaction_order: 0,
            pending_attacks: 0,
            mut_b: 0,
            extra_rally_atk: 0,
            granted_drs: [0; 2],
            salvage_slots: [0; 2],
            tier_and_dr_len: 0,
            deaths_since_avenge: 0,
            took_damage_events: 0,
            shield_hits: 0,
            dr_overflow_slot: NO_SLOT,
            meta_packed: 0,
            leapfrogger_normal: 0,
            leapfrogger_golden: 0,
        }
    }
}

impl Unit {
    #[inline(always)]
    pub(super) fn tpl(self, templates: &[UnitTemplate]) -> &UnitTemplate {
        &templates[usize::from(self.template)]
    }

    #[inline(always)]
    pub(super) fn is_dead(self) -> bool {
        self.health <= 0 || self.bit(ubits::LETHAL_HIT)
    }

    #[inline(always)]
    pub(super) fn has_any_deathrattle(self) -> bool {
        self.dr_len() > 0
            || self.granted_dr_len() > 0
            || self.leapfrogger_normal > 0
            || self.leapfrogger_golden > 0
            || self.bit(ubits::FRAGRANT_PHYLACTERY)
            || matches!(
                self.deity(),
                Some((DeityKind::YShaarj | DeityKind::NZoth, _))
            )
    }

    #[inline(always)]
    pub(super) fn taunt_stripped(self) -> bool {
        self.deaths_since_avenge & 0x80 != 0
    }

    #[inline(always)]
    pub(super) fn set_taunt_stripped(&mut self, stripped: bool) {
        if stripped {
            self.deaths_since_avenge |= 0x80;
        } else {
            self.deaths_since_avenge &= !0x80;
        }
    }

    #[inline(always)]
    pub(super) fn reborn_full_enchant(self) -> bool {
        self.deaths_since_avenge & 0x40 != 0
    }

    #[inline(always)]
    pub(super) fn set_reborn_full_enchant(&mut self, full: bool) {
        if full {
            self.deaths_since_avenge |= 0x40;
        } else {
            self.deaths_since_avenge &= !0x40;
        }
    }

    #[inline(always)]
    pub(super) fn bit(self, mask: u32) -> bool {
        self.bits & mask != 0
    }

    #[inline(always)]
    pub(super) fn set_bit(&mut self, mask: u32, value: bool) {
        if value {
            self.bits |= mask;
        } else {
            self.bits &= !mask;
        }
    }

    #[inline(always)]
    pub(super) fn flags(self) -> u16 {
        (self.bits & ubits::FLAGS_MASK) as u16
    }

    #[inline(always)]
    pub(super) fn initial_flags(self) -> u16 {
        ((self.bits >> ubits::INIT_SHIFT) & ubits::FLAGS_MASK) as u16
    }

    #[inline(always)]
    pub(super) fn set_flags(&mut self, flags: u16) {
        self.bits = (self.bits & !ubits::FLAGS_MASK) | (u32::from(flags) & ubits::FLAGS_MASK);
    }

    #[inline(always)]
    pub(super) fn set_initial_flags(&mut self, flags: u16) {
        self.bits = (self.bits & !(ubits::FLAGS_MASK << ubits::INIT_SHIFT))
            | ((u32::from(flags) & ubits::FLAGS_MASK) << ubits::INIT_SHIFT);
    }

    #[inline(always)]
    pub(super) fn add_flag_bits(&mut self, mask: u16) {
        self.bits |= u32::from(mask) & ubits::FLAGS_MASK;
    }

    #[inline(always)]
    pub(super) fn add_initial_flag_bits(&mut self, mask: u16) {
        self.bits |= (u32::from(mask) & ubits::FLAGS_MASK) << ubits::INIT_SHIFT;
    }

    #[inline(always)]
    pub(super) fn tier(&self) -> u8 {
        self.tier_and_dr_len & 0x7
    }

    #[inline(always)]
    pub(super) fn dr_len(&self) -> u8 {
        self.tier_and_dr_len >> 3
    }

    #[inline(always)]
    pub(super) fn set_dr_len(&mut self, len: u8) {
        self.tier_and_dr_len = self.tier() | (len << 3);
    }

    #[inline(always)]
    pub(super) fn shield_hits(self) -> u8 {
        self.shield_hits
    }

    #[inline(always)]
    pub(super) fn set_shield_hits(&mut self, hits: u8) {
        self.shield_hits = hits;
    }

    #[inline(always)]
    pub(super) fn deity(self) -> Option<(DeityKind, bool)> {
        match self.meta_packed & 0x7 {
            1 => Some((DeityKind::CThun, false)),
            2 => Some((DeityKind::CThun, true)),
            3 => Some((DeityKind::YShaarj, false)),
            4 => Some((DeityKind::YShaarj, true)),
            5 => Some((DeityKind::NZoth, false)),
            6 => Some((DeityKind::NZoth, true)),
            _ => None,
        }
    }

    #[inline(always)]
    pub(super) fn set_deity(&mut self, deity: Option<(DeityKind, bool)>) {
        let code = match deity {
            None => 0,
            Some((DeityKind::CThun, false)) => 1,
            Some((DeityKind::CThun, true)) => 2,
            Some((DeityKind::YShaarj, false)) => 3,
            Some((DeityKind::YShaarj, true)) => 4,
            Some((DeityKind::NZoth, false)) => 5,
            Some((DeityKind::NZoth, true)) => 6,
        };
        self.meta_packed = (self.meta_packed & !0x7) | code;
    }

    #[inline(always)]
    pub(super) fn salvage_len(self) -> u8 {
        (self.meta_packed >> 3) & 0x3
    }

    #[inline(always)]
    pub(super) fn set_salvage_len(&mut self, len: u8) {
        self.meta_packed = (self.meta_packed & !(0x3 << 3)) | ((len & 0x3) << 3);
    }

    #[inline(always)]
    pub(super) fn granted_dr_len(self) -> u8 {
        (self.meta_packed >> 5) & 0x7
    }

    #[inline(always)]
    pub(super) fn set_granted_dr_len(&mut self, len: u8) {
        self.meta_packed = (self.meta_packed & !(0x7 << 5)) | ((len & 0x7) << 5);
    }

    #[inline(always)]
    pub(super) fn is_tribe(&self, tribe: Tribe) -> bool {
        self.tribes & (tribe.bit() | Tribe::All.bit()) != 0
    }

    #[inline(always)]
    pub(super) fn has(self, keyword: Keyword, templates: &[UnitTemplate]) -> bool {
        self.flags() & keyword.bit() != 0
            || (keyword == Keyword::Taunt
                && !self.taunt_stripped()
                && self.tpl(templates).taunt_while_shielded
                && self.flags() & Keyword::DivineShield.bit() != 0)
    }

    #[inline(always)]
    pub(super) fn clear(&mut self, keyword: Keyword) {
        if keyword == Keyword::Venomous && (self.flags() & Keyword::Venomous.bit()) != 0 {
            self.set_bit(ubits::VENOMOUS_LOST, true);
        }
        let next = self.flags() & !keyword.bit();
        self.set_flags(next);
        if keyword == Keyword::DivineShield {
            self.set_shield_hits(0);
        }
    }

    #[inline(always)]
    pub(super) fn grant_divine_shield(&mut self) {
        self.add_flag_bits(Keyword::DivineShield.bit());
        let hits = if self.flags() & Keyword::TorethShield.bit() != 0 {
            3
        } else {
            1
        };
        if self.shield_hits() < hits {
            self.set_shield_hits(hits);
        }
    }

    #[inline(always)]
    pub(super) fn check_attack_threshold(&mut self) -> bool {
        if self.bit(ubits::SHIELD_AT_6_ATTACK) && self.attack >= 6 {
            self.set_bit(ubits::SHIELD_AT_6_ATTACK, false);
            let had_shield = self.flags() & Keyword::DivineShield.bit() != 0;
            self.grant_divine_shield();
            return !had_shield;
        }
        false
    }

    #[inline(always)]
    pub(super) fn buff(&mut self, attack: u16, health: u16) -> bool {
        self.attack = self.attack.saturating_add(i32::from(attack));
        self.health = self.health.saturating_add(i32::from(health));
        self.check_attack_threshold()
    }

    #[inline(always)]
    pub(super) fn add_stats(&mut self, attack: i32, health: i32) -> bool {
        self.attack = self.attack.saturating_add(attack);
        self.health = self.health.saturating_add(health);
        self.check_attack_threshold()
    }

    #[inline(always)]
    pub(super) fn gain_undead_attack(&mut self, bonus: u32) {
        if self.is_tribe(Tribe::Undead) && bonus > 0 {
            self.attack = super::add_attack(self.attack, bonus);
            self.reborn_attack = super::add_attack(self.reborn_attack, bonus);
            self.check_attack_threshold();
        }
    }

    #[inline(always)]
    pub(super) fn apply_combat_aura(&mut self, aura: CombatAura, templates: &[UnitTemplate]) {
        if aura.all_attack != 0 || aura.all_health != 0 {
            self.add_stats(aura.all_attack, aura.all_health);
        }
        if aura.undead_attack != 0 && self.is_tribe(Tribe::Undead) {
            self.add_stats(aura.undead_attack, 0);
        }
        if (aura.tier3_or_lower_attack != 0 || aura.tier3_or_lower_health != 0) && self.tier() <= 3
        {
            self.add_stats(aura.tier3_or_lower_attack, aura.tier3_or_lower_health);
        }
        if aura.sky_pirate_attack != 0 && self.tpl(templates).is_sky_pirate {
            self.add_stats(aura.sky_pirate_attack, 0);
        }
    }

    #[inline(always)]
    pub(super) fn queue_attacks(&mut self, count: u8, issued: &mut u16) {
        if self.pending_attacks == 0 {
            *issued = issued.saturating_add(1);
            self.reaction_order = *issued;
        }
        self.pending_attacks = self.pending_attacks.saturating_add(u16::from(count));
    }

    #[inline(always)]
    pub(super) fn knight_died(&mut self, deaths: u32, templates: &[UnitTemplate]) {
        if let Some(knight) = self.tpl(templates).eternal_knight {
            let mut k = knight;
            k.previous_deaths = u32::try_from(self.mut_a.max(0)).unwrap_or(0);
            k.previous_deaths = k.previous_deaths.saturating_add(deaths);
            self.mut_a = i32::try_from(k.previous_deaths).unwrap_or(i32::MAX);
            let d = i32::try_from(deaths).unwrap_or(i32::MAX);
            let (attack, health) = k.stats_per_death();
            self.attack = self.attack.saturating_add(attack.saturating_mul(d));
            self.health = self.health.saturating_add(health.saturating_mul(d));
            self.check_attack_threshold();
        }
    }

    #[inline(always)]
    pub(super) fn sanlayn_scribe_died(&mut self, deaths: u32, templates: &[UnitTemplate]) {
        if let Some(scribe) = self.tpl(templates).sanlayn_scribe {
            let mut s = scribe;
            s.previous_deaths = u32::try_from(self.mut_a.max(0)).unwrap_or(0);
            s.previous_deaths = s.previous_deaths.saturating_add(deaths);
            self.mut_a = i32::try_from(s.previous_deaths).unwrap_or(i32::MAX);
            let d = i32::try_from(deaths).unwrap_or(i32::MAX);
            let (attack, health) = s.stats_per_death();
            self.attack = self.attack.saturating_add(attack.saturating_mul(d));
            self.health = self.health.saturating_add(health.saturating_mul(d));
            self.check_attack_threshold();
        }
    }

    pub(super) fn from_minion_compiled(
        minion: &Minion,
        spawns: &mut Vec<Spawn>,
        templates: &mut Vec<UnitTemplate>,
        golden_units: &mut Vec<Unit>,
        dr_overflow: &mut [[u16; 10]; 3],
        dr_overflow_len: &mut u8,
    ) -> Result<Self> {
        anyhow::ensure!(
            minion.attack >= 0 && minion.health > 0 && minion.tier <= 7,
            "Invalid minion attack, health, or tier"
        );
        // Mission progress occupies mut_b; these effects already own that slot.
        if minion.combat_mission.is_some() {
            let counter_in_use =
                matches!(minion.on_summon, Some(OnSummonEffect::StalwartKodo { .. }))
                    || matches!(
                        minion.on_friendly_attack,
                        Some(OnFriendlyAttackEffect::Eclipsion { .. })
                    )
                    || matches!(
                        minion.on_friendly_death,
                        Some(OnFriendlyDeathEffect::ShadowyConstruct { .. })
                    )
                    || matches!(
                        minion.on_take_damage,
                        Some(OnTakeDamageEffect::ImproveBloodGems { .. })
                    )
                    || [minion.rally, minion.extra_rally]
                        .into_iter()
                        .flatten()
                        .any(|rally| {
                            matches!(
                                rally,
                                RallyEffect::BuffEachTribeAndImprove { .. }
                                    | RallyEffect::MultiplyOwnStats { .. }
                            )
                        })
                    || (minion.on_lose_shield.is_some()
                        && matches!(
                            minion.start_of_combat,
                            Some(StartOfCombat::BuffWarband { .. })
                        ));
            anyhow::ensure!(
                !counter_in_use,
                "Combat Mission conflicts with another per-minion counter"
            );
        }
        let permanent_flags = minion
            .keywords
            .iter()
            .fold(0, |mask, keyword| mask | keyword.bit());
        let temp_flags = minion
            .temporary_keywords
            .iter()
            .fold(0, |mask, keyword| mask | keyword.bit());
        let mut flags = permanent_flags | temp_flags;
        if minion.shield_at_6_attack && minion.attack >= 6 {
            flags |= Keyword::DivineShield.bit();
        }
        let initial_flags = permanent_flags & !Keyword::TorethShield.bit();
        let reborn_attack = minion.reborn_attack.unwrap_or(minion.attack);
        anyhow::ensure!(reborn_attack >= 0, "Reborn attack cannot be negative");

        let mut dr_ids = [0_u16; MAX_UNIT_DEATHRATTLES];
        let mut dr_len = 0_u8;
        // Local change: Y'Shaarj may already be on the board in Duos. It is a Deity, so its
        // Deathrattle must not bring back itself.
        let mut yshaarj = None;
        for effect in minion
            .deathrattle
            .iter()
            .chain(&minion.extra_deathrattles)
            .take(MAX_UNIT_DEATHRATTLES)
        {
            if let Some(crate::FriendlyDeathrattle::SummonDeadAberrations { count }) =
                effect.friendly_effect
            {
                yshaarj = Some((DeityKind::YShaarj, count.get() > 2));
                continue;
            }
            dr_ids[usize::from(dr_len)] = Spawn::register(effect, spawns)?.get() as u16;
            dr_len += 1;
        }
        let rally_spawn = match minion.rally {
            Some(RallyEffect::SummonTastyLobster { golden }) => {
                let dr = Deathrattle {
                    count: 0,
                    friendly_effect: Some(crate::FriendlyDeathrattle::TastyLobster { golden }),
                    ..Deathrattle::default()
                };
                Some(Spawn::register(&dr, spawns)?)
            }
            _ => None,
        };

        let golden_slot = if let Some(golden) = minion.golden_upgrade.as_deref() {
            let mut golden_unit =
                Self::from_minion_only(golden, spawns, templates, dr_overflow, dr_overflow_len)?;
            golden_unit.set_bit(ubits::GOLDEN, true);
            golden_units.push(golden_unit);
            NonZeroU16::new(golden_units.len() as u16)
        } else {
            None
        };

        let mut tpl = UnitTemplate {
            base_attack: minion.base_attack.unwrap_or(minion.attack),
            base_health: minion.base_health.unwrap_or(minion.health),
            base_flags: initial_flags,
            base_dr: if minion.deathrattle.is_some() && yshaarj.is_none() {
                dr_ids[0]
            } else {
                0
            },
            golden_slot,
            avenge: minion.avenge,
            rally: minion.rally,
            rally_spawn,
            start_of_combat: minion.start_of_combat,
            start_of_combat_rule: minion.start_of_combat_rule,
            extra_start_of_combat_rule: minion.extra_start_of_combat_rule,
            on_reborn: minion.on_reborn,
            on_summon: minion.on_summon,
            on_friendly_attack: minion.on_friendly_attack,
            on_attacked: minion.on_attacked,
            combat_mission: minion.combat_mission,
            on_bonus_keyword_gained: minion.on_bonus_keyword_gained,
            on_excess_summon: minion.on_excess_summon,
            on_friendly_death: minion.on_friendly_death,
            on_lose_shield: minion.on_lose_shield,
            shield_prevented_attack_mult: minion.shield_prevented_attack_mult,
            on_take_damage: minion.on_take_damage,
            on_friendly_kill: minion.on_friendly_kill,
            on_ally_stat_gain: minion.on_ally_stat_gain,
            on_friendly_taunt_attacked: minion.on_friendly_taunt_attacked,
            on_card_added_to_hand: minion.on_card_added_to_hand,
            on_battlecry_triggered: minion.on_battlecry_triggered,
            on_tavern_spell_cast: minion.on_tavern_spell_cast,
            on_self_kill: minion.on_self_kill,
            combat_stat_doubler: minion.combat_stat_doubler,
            tavern_spell_aura: minion.tavern_spell_aura,
            targeted_spell_extra_casts: minion.targeted_spell_extra_casts,
            tavern_spell_scaling: minion.tavern_spell_scaling,
            extra_rally: minion.extra_rally,
            deathrattle_scaling: minion.deathrattle_scaling,
            deathrattle_warband_scaling: minion.deathrattle_warband_scaling,
            other_tribe_attack_aura: minion.other_tribe_attack_aura,
            deathrattle_extra_triggers: minion.deathrattle_extra_triggers,
            excess_damage_cleave: minion.excess_damage_cleave,
            battlecry_extra_triggers: minion.battlecry_extra_triggers,
            spell_extra_casts: minion.spell_extra_casts,
            remembered_elements: minion.remembered_elements,
            eternal_knight: minion.eternal_knight,
            sanlayn_scribe: minion.sanlayn_scribe,
            on_blood_gem_effect: minion.on_blood_gem_effect,
            battlecry_effect: minion.battlecry_effect,
            in_hand_soc: minion.in_hand_soc,
            on_blood_gem: minion.on_blood_gem,
            on_demon_damage: minion.on_demon_damage,
            fish_copies: minion.fish_copies,
            was_golden: minion.golden,
            is_beetle: minion.is_beetle,
            is_whelp: minion.is_whelp,
            is_sky_pirate: minion.is_sky_pirate,
            is_fishbait: minion.is_fishbait,
            cannot_be_salvaged: minion.cannot_be_salvaged,
            has_battlecry: minion.has_battlecry,
            is_scrapsmith: minion.is_scrapsmith,
            is_automaton: minion.is_automaton,
            is_volumizer: minion.is_volumizer,
            is_buddy: minion.is_buddy,
            is_flighty_scout: minion.is_flighty_scout,
            is_brann: minion.is_brann,
            is_magnetic: false,
            taunt_while_shielded: minion.taunt_while_shielded,
            hooks: 0,
        };
        tpl.finalize_hooks();
        templates.push(tpl);
        let template = (templates.len() - 1) as u16;

        let mut unit = Self {
            attack: minion.attack,
            health: minion.health,
            reborn_attack,
            damage: minion.initial_damage.max(0),
            blood_gem_atk: minion.blood_gem_stats_applied.0,
            blood_gem_hp: minion.blood_gem_stats_applied.1,
            mut_a: 0,
            bits: 0,
            drs: [dr_ids[0], dr_ids[1]],
            template,
            tribes: minion.tribes.iter().fold(0, |m, t| m | t.bit()),
            tier_and_dr_len: (dr_len << 3) | minion.tier,
            dr_overflow_slot: NO_SLOT,
            ..Self::default()
        };
        unit.set_flags(flags);
        unit.set_initial_flags(initial_flags);
        let hits = if flags & Keyword::TorethShield.bit() != 0 {
            3
        } else {
            u8::from(flags & Keyword::DivineShield.bit() != 0)
        };
        unit.set_shield_hits(hits);
        unit.set_deity(yshaarj);
        unit.set_bit(ubits::GOLDEN, minion.golden);
        unit.set_bit(
            ubits::SHIELD_AT_6_ATTACK,
            minion.shield_at_6_attack && minion.attack < 6,
        );
        let mut s_len = 0_u8;
        for &slot in minion.salvage_slots.iter().take(2) {
            unit.salvage_slots[usize::from(s_len)] = slot;
            s_len += 1;
        }
        unit.set_salvage_len(s_len);
        if dr_len > 2 {
            let bucket = usize::from(*dr_overflow_len);
            if bucket < dr_overflow.len() {
                let extra = usize::from(dr_len - 2).min(dr_overflow[bucket].len());
                dr_overflow[bucket][..extra].copy_from_slice(&dr_ids[2..2 + extra]);
                unit.dr_overflow_slot = (unit.dr_overflow_slot & 0xF0) | (*dr_overflow_len & 0x0F);
                *dr_overflow_len += 1;
            }
        }
        Self::init_mut_fields(&mut unit, &templates[usize::from(template)]);
        unit.check_attack_threshold();
        Ok(unit)
    }

    fn from_minion_only(
        minion: &Minion,
        spawns: &mut Vec<Spawn>,
        templates: &mut Vec<UnitTemplate>,
        dr_overflow: &mut [[u16; 10]; 3],
        dr_overflow_len: &mut u8,
    ) -> Result<Self> {
        let mut copy = minion.clone();
        copy.golden_upgrade = None;
        let mut dummy = Vec::new();
        Self::from_minion_compiled(
            &copy,
            spawns,
            templates,
            &mut dummy,
            dr_overflow,
            dr_overflow_len,
        )
    }

    pub(super) fn init_mut_fields(&mut self, tpl: &UnitTemplate) {
        if let Some(knight) = tpl.eternal_knight {
            self.mut_a = i32::try_from(knight.previous_deaths).unwrap_or(i32::MAX);
        } else if let Some(scribe) = tpl.sanlayn_scribe {
            self.mut_a = i32::try_from(scribe.previous_deaths).unwrap_or(i32::MAX);
        } else if let Some(OnSummonEffect::LurkingLeviathan { bonus, .. }) = tpl.on_summon {
            self.mut_a = bonus;
        } else if let Some(OnSummonEffect::StalwartKodo { charges, .. }) = tpl.on_summon {
            self.mut_b = u16::from(charges);
        } else if let Some(OnFriendlyAttackEffect::Eclipsion { charges }) = tpl.on_friendly_attack {
            self.mut_b = u16::from(charges);
        } else if let Some(OnFriendlyDeathEffect::ShadowyConstruct { charges }) =
            tpl.on_friendly_death
        {
            self.mut_b = u16::from(charges);
        } else if let Some(OnTakeDamageEffect::ImproveBloodGems { charges, .. }) =
            tpl.on_take_damage
        {
            self.mut_b = u16::from(charges);
        } else if let Some(RallyEffect::MultiplyOwnStats { charges, .. }) = tpl.rally {
            self.mut_b = u16::from(charges);
        } else if let Some(RallyEffect::BuffEachTribeAndImprove { attack, health, .. }) = tpl.rally
        {
            self.mut_a = i32::from(attack);
            self.mut_b = health;
        } else if tpl.on_lose_shield.is_some()
            && let Some(StartOfCombat::BuffWarband { attack, health }) = tpl.start_of_combat
        {
            self.mut_a = i32::from(attack);
            self.mut_b = health;
        }
        if let Some(mission) = tpl.combat_mission {
            self.mut_b = mission.remaining;
        }
    }
}

pub(super) mod bbits {
    pub(crate) const BLESSED_OR_BLIGHTED: u16 = 1 << 0;
    pub(crate) const ANOMALOUS_TWIN: u16 = 1 << 1;
    pub(crate) const WINGMEN: u16 = 1 << 2;
    pub(crate) const TENTACULAR_PENDING: u16 = 1 << 3;
    pub(crate) const HAS_SOC: u16 = 1 << 4;
    pub(crate) const DEITY_AWAKENED: u16 = 1 << 5;
    pub(crate) const BOOM_CONTROLLER_FIRED: u16 = 1 << 6;
    pub(crate) const FIRST_DEATH_SHARED: u16 = 1 << 7;
    pub(crate) const FIRST_SUMMON_CAPTURED: u16 = 1 << 8;
    pub(crate) const FIRST_SOC_CONSUMED: u16 = 1 << 9;
    pub(crate) const HAS_LOCKBOX: u16 = 1 << 10;
    pub(crate) const HAS_FIRST_DEAD_DEMON: u16 = 1 << 11;
    pub(crate) const DEFER_SPACE_SUMMONS: u16 = 1 << 12;
    pub(crate) const DEITY_EVER_AWAKENED: u16 = 1 << 13;
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Board {
    pub(super) slots: [Unit; MAX_BOARD_SIZE],
    pub(super) hand: [Unit; MAX_HAND_SIZE],
    pub(super) side_pool: [Unit; 8],
    pub(super) space_queue: [Option<SpaceSummon>; 8],
    pub(super) dr_overflow: [[u16; 10]; 3],
    pub(super) granted_dr_overflow: [[u8; 4]; 2],
    pub(super) hand_owners: [u16; MAX_HAND_SIZE],
    pub(super) saved_slots: [u8; 8],
    pub(super) resummon_slots: [u8; 3],
    pub(super) dead_aberration_slots: [u8; 4],
    pub(super) dead_mech_slots: [u8; 4],
    pub(super) secrets: [Option<CombatSecret>; 5],
    pub(super) side_avenge_deaths: [u8; 6],
    pub(super) side_avenge_atk_step: [u16; 6],
    pub(super) side_avenge_hp_step: [u16; 6],
    pub(super) blood_gem: BloodGem,
    pub(super) undead_attack_bonus: u32,
    pub(super) undead_attack_gained_in_combat: u32,
    pub(super) beetle_attack_bonus: u32,
    pub(super) beetle_health_bonus: u32,
    pub(super) beast_aura_attack: i32,
    pub(super) beast_aura_health: i32,
    pub(super) beast_aura_in_hand: (i32, i32),
    pub(super) minion_aura_attack: i32,
    pub(super) deity_attack: i32,
    pub(super) deity_health: i32,
    pub(super) knight_deaths: u32,
    pub(super) eternal_knight_bonus: (i32, i32),
    pub(super) automaton_count: u32,
    pub(super) spells_cast_this_game: u32,
    pub(super) tavern_spells_cast_this_game: u32,
    pub(super) sanlayn_scribe_deaths: u32,
    pub(super) elementals_played: u32,
    pub(super) discarded_this_game: u32,
    pub(super) volumizer_bonus: (i32, i32),
    pub(super) whelp_bonus: (i32, i32),
    pub(super) automaton_bonus_gained_in_combat: (i32, i32),
    pub(super) active_hooks: u32,
    pub(super) tasty_lobster_level: u16,
    pub(super) tavern_spell_bonus: (u16, u16),
    pub(super) fang_anklet_bonus: (u16, u16),
    pub(super) tumbling_disaster_bonus: (u16, u16),
    pub(super) snarky_portrait_bonus: u16,
    pub(super) kibble_beast_attack: u16,
    pub(super) mechs_died_this_combat: u16,
    pub(super) friendly_deaths_this_combat: u16,
    pub(super) serial: u16,
    pub(super) state_bits: u16,
    pub(super) len: u8,
    pub(super) next_attacker: u8,
    pub(super) tier: u8,
    pub(super) side_index: u8,
    pub(super) start_mode_is_snapshot: bool,
    pub(super) hand_len: u8,
    pub(super) side_pool_len: u8,
    pub(super) saved_len: u8,
    pub(super) resummon_len: u8,
    pub(super) dead_aberration_count: u8,
    pub(super) dead_mech_count: u8,
    pub(super) first_dead_demon_slot: u8,
    pub(super) space_queue_len: u8,
    pub(super) secrets_len: u8,
    pub(super) dr_overflow_len: u8,
    pub(super) granted_dr_overflow_len: u8,
    pub(super) last_aberration_death_slot: u8,
    pub(super) deity_remaining: u8,
    pub(super) deity_packed: u8,
    pub(super) deathly_phylactery_charges: u8,
    pub(super) boon_of_beetles: u8,
    pub(super) diremuck_summons: u8,
    pub(super) reinforced_shield_charges: u8,
    pub(super) twin_lanterns_charges: u8,
    pub(super) mechagon_adapter_charges: u8,
    pub(super) faerie_dragon_scale_charges: u8,
    pub(super) deathtouch_apple_charges: u8,
    pub(super) tide_raiser_portrait_charges: u8,
    pub(super) divine_signet_charges: u8,
    pub(super) funeral_wreath_charges: u8,
    pub(super) tumbling_avenge_deaths: u8,
}

impl Board {
    #[inline(always)]
    pub(super) fn bbit(&self, mask: u16) -> bool {
        self.state_bits & mask != 0
    }

    #[inline(always)]
    pub(super) fn set_bbit(&mut self, mask: u16, value: bool) {
        if value {
            self.state_bits |= mask;
        } else {
            self.state_bits &= !mask;
        }
    }

    #[inline(always)]
    pub(super) fn len(&self) -> usize {
        usize::from(self.len)
    }

    #[inline(always)]
    pub(super) fn has_dead(&self) -> bool {
        self.slots[..self.len()].iter().any(|u| u.is_dead())
    }

    #[inline(always)]
    pub(super) fn next_attacker_idx(&self) -> usize {
        usize::from(self.next_attacker)
    }

    #[inline(always)]
    pub(super) fn deity(&self) -> Option<Deity> {
        let (kind, golden) = match self.deity_packed {
            1 => (DeityKind::CThun, false),
            2 => (DeityKind::CThun, true),
            3 => (DeityKind::YShaarj, false),
            4 => (DeityKind::YShaarj, true),
            5 => (DeityKind::NZoth, false),
            6 => (DeityKind::NZoth, true),
            _ => return None,
        };
        Some(Deity {
            kind,
            golden,
            remaining: self.deity_remaining,
            attack: self.deity_attack,
            health: self.deity_health,
        })
    }

    pub(super) fn set_deity(&mut self, deity: Option<Deity>) {
        match deity {
            None => {
                self.deity_packed = 0;
                self.deity_remaining = 0;
                self.deity_attack = 0;
                self.deity_health = 0;
            }
            Some(d) => {
                self.deity_packed = match (d.kind, d.golden) {
                    (DeityKind::CThun, false) => 1,
                    (DeityKind::CThun, true) => 2,
                    (DeityKind::YShaarj, false) => 3,
                    (DeityKind::YShaarj, true) => 4,
                    (DeityKind::NZoth, false) => 5,
                    (DeityKind::NZoth, true) => 6,
                };
                self.deity_remaining = d.remaining;
                self.deity_attack = d.attack;
                self.deity_health = d.health;
            }
        }
    }

    pub(super) fn apply_combat_effects_init(&mut self, effects: &CombatEffects) {
        self.set_bbit(bbits::BLESSED_OR_BLIGHTED, effects.blessed_or_blighted);
        self.set_bbit(bbits::ANOMALOUS_TWIN, effects.anomalous_twin);
        self.set_bbit(bbits::WINGMEN, effects.wingmen);
        self.set_bbit(bbits::HAS_LOCKBOX, effects.has_lockbox);
        self.set_bbit(bbits::TENTACULAR_PENDING, effects.tentacular.is_some());
        self.deathly_phylactery_charges = effects.deathly_phylactery_charges;
        self.boon_of_beetles = effects.boon_of_beetles;
        self.diremuck_summons = effects.diremuck_summons;
        self.reinforced_shield_charges = effects.reinforced_shield_charges;
        self.twin_lanterns_charges = effects.twin_lanterns_charges;
        self.mechagon_adapter_charges = effects.mechagon_adapter_charges;
        self.faerie_dragon_scale_charges = effects.faerie_dragon_scale_charges;
        self.deathtouch_apple_charges = effects.deathtouch_apple_charges;
        self.tide_raiser_portrait_charges = effects.tide_raiser_portrait_charges;
        self.divine_signet_charges = effects.divine_signet_charges;
        self.funeral_wreath_charges = effects.funeral_wreath_charges;
        self.fang_anklet_bonus = effects.fang_anklet_bonus;
        self.tumbling_disaster_bonus = effects.tumbling_disaster_bonus;
        self.snarky_portrait_bonus = effects.snarky_portrait_bonus;
        self.kibble_beast_attack = effects.kibble_beast_attack;
        self.secrets = effects.secrets;
        self.secrets_len = effects.secrets_len;
    }

    #[inline(always)]
    pub(super) fn recompute_hooks(&mut self, templates: &[UnitTemplate]) {
        let mut h = 0_u32;
        for unit in &self.slots[..self.len()] {
            if !unit.is_dead() {
                h |= unit.tpl(templates).hooks;
            }
        }
        self.active_hooks = h;
    }

    #[inline(always)]
    pub(super) fn first_dead_demon(&self) -> Option<Unit> {
        self.bbit(bbits::HAS_FIRST_DEAD_DEMON)
            .then(|| self.side_pool[usize::from(self.first_dead_demon_slot)])
    }

    #[inline(always)]
    pub(super) fn has_in_hand_soc(&self, templates: &[UnitTemplate]) -> bool {
        self.hand[..usize::from(self.hand_len)]
            .iter()
            .any(|u| !u.bit(ubits::IN_HAND_SOC_CONSUMED) && u.tpl(templates).in_hand_soc.is_some())
    }

    pub(super) fn alloc_side_unit(&mut self, unit: Unit) -> Option<u8> {
        let idx = usize::from(self.side_pool_len);
        if idx >= self.side_pool.len() {
            return None;
        }
        self.side_pool[idx] = unit;
        self.side_pool_len += 1;
        Some(idx as u8)
    }

    pub(super) fn push_unit_dr(&mut self, unit: &mut Unit, dr_id: u16) {
        let len = usize::from(unit.dr_len());
        if len >= MAX_UNIT_DEATHRATTLES {
            return;
        }
        if len < 2 {
            unit.drs[len] = dr_id;
            unit.set_dr_len(unit.dr_len() + 1);
            return;
        }
        let mut bucket = usize::from(unit.dr_overflow_slot & 0x0F);
        if bucket == 0x0F {
            let next = usize::from(self.dr_overflow_len);
            if next >= self.dr_overflow.len() {
                return;
            }
            bucket = next;
            self.dr_overflow_len += 1;
            unit.dr_overflow_slot = (unit.dr_overflow_slot & 0xF0) | ((bucket as u8) & 0x0F);
        }
        let offset = len - 2;
        if offset < self.dr_overflow[bucket].len() {
            self.dr_overflow[bucket][offset] = dr_id;
            unit.set_dr_len(unit.dr_len() + 1);
        }
    }

    pub(super) fn unit_dr_at(&self, unit: &Unit, index: usize) -> Option<NonZeroUsize> {
        if index >= usize::from(unit.dr_len()) {
            return None;
        }
        let raw = if index < 2 {
            unit.drs[index]
        } else {
            let bucket = usize::from(unit.dr_overflow_slot & 0x0F);
            if bucket < self.dr_overflow.len() {
                let offset = index - 2;
                *self.dr_overflow[bucket].get(offset)?
            } else {
                0
            }
        };
        NonZeroUsize::new(usize::from(raw))
    }

    pub(super) fn push_unit_granted_dr(&mut self, unit: &mut Unit, dr_id: u8) {
        if dr_id == 0 {
            return;
        }
        let len = usize::from(unit.granted_dr_len());
        if len >= 6 {
            return;
        }
        if len < 2 {
            unit.granted_drs[len] = dr_id;
            unit.set_granted_dr_len((len + 1) as u8);
            return;
        }
        let mut bucket = usize::from((unit.dr_overflow_slot >> 4) & 0x0F);
        if bucket == 0x0F {
            let next = usize::from(self.granted_dr_overflow_len);
            if next >= self.granted_dr_overflow.len() {
                return;
            }
            bucket = next;
            self.granted_dr_overflow_len += 1;
            unit.dr_overflow_slot = (unit.dr_overflow_slot & 0x0F) | ((bucket as u8) << 4);
        }
        let offset = len - 2;
        if bucket < self.granted_dr_overflow.len()
            && offset < self.granted_dr_overflow[bucket].len()
        {
            self.granted_dr_overflow[bucket][offset] = dr_id;
            unit.set_granted_dr_len((len + 1) as u8);
        }
    }

    pub(super) fn unit_granted_dr_at(&self, unit: &Unit, index: usize) -> u8 {
        if index >= usize::from(unit.granted_dr_len()) {
            return 0;
        }
        if index < 2 {
            unit.granted_drs[index]
        } else {
            let bucket = usize::from((unit.dr_overflow_slot >> 4) & 0x0F);
            self.granted_dr_overflow
                .get(bucket)
                .and_then(|arr| arr.get(index - 2))
                .copied()
                .unwrap_or(0)
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct FightState {
    pub(super) boards: [Board; 2],
}

#[derive(Clone, Copy)]
pub(super) struct CombatPools<'a> {
    pub(super) spawns: &'a [Spawn],
    pub(super) templates: &'a [UnitTemplate],
    pub(super) granted_drs: &'a [GrantedDeathrattleKind],
    pub(super) static_effects: [&'a StaticEffects; 2],
    pub(super) teammate_minions: [&'a [Unit]; 2],
    pub(super) starting_boards: [&'a [Unit]; 2],
    pub(super) undead: &'a [Unit],
    pub(super) deathrattle: &'a [Unit],
    pub(super) shop: &'a [Unit],
    pub(super) undead_creations: &'a [Unit],
    pub(super) golden_units: &'a [Unit],
}
