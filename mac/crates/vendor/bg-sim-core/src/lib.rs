pub mod coverage;
mod fight;
pub mod observed;
pub mod relevance;
mod rules;
pub mod season_15;
pub mod support;
pub mod swings;

pub use swings::{KeySwingFactor, KeySwingsReport, SwingKind, analyze_key_swings};

use anyhow::{Result, ensure};
pub use bg_state_engine::BloodGem;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::num::{NonZeroI32, NonZeroU8};
use std::time::{Duration, Instant};

pub const MAX_BOARD_SIZE: usize = 7;
const MAX_DAMAGE: usize = 7 + 2 * MAX_BOARD_SIZE * 7;
const HISTOGRAM_SIZE: usize = MAX_DAMAGE * 2 + 1;
const BATCH: u32 = 250;
const FIRST_PRECISION_CHECK_BATCHES: u32 = 4;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Keyword {
    Taunt,
    DivineShield,
    Reborn,
    Venomous,
    Poisonous,
    Windfury,
    Stealth,
    Cleave,
    TorethShield,
    ImmuneWhileAttacking,
    Resilient,
}

const SEASON_15_BONUS_KEYWORDS: [Keyword; 6] = [
    Keyword::Taunt,
    Keyword::DivineShield,
    Keyword::Reborn,
    Keyword::Windfury,
    Keyword::Venomous,
    Keyword::Resilient,
];

/// Apply 37.2 rules and printed values while preserving current board stats.
pub fn apply_season_15_card_rules(card_id: &str, minion: &mut Minion) {
    let changes = season_15::card_changes(card_id, minion.golden);
    if let Some(tier) = changes.tier {
        minion.tier = tier;
    }
    if let Some(attack) = changes.attack {
        if minion.reborn_attack.is_none() || minion.reborn_attack == minion.base_attack {
            minion.reborn_attack = Some(attack);
        }
        minion.base_attack = Some(attack);
    }
    if let Some(health) = changes.health {
        minion.base_health = Some(health);
    }

    let copies = if season_15::is_golden_card_id(card_id, minion.golden) {
        NonZeroU8::new(2).unwrap()
    } else {
        NonZeroU8::MIN
    };
    match card_id {
        "BG22_402" | "BG22_402_G" => {
            minion.start_of_combat_rule = Some(StartOfCombatRule::MantidQueen {
                rolls_per_tribe: copies,
            });
        }
        "BG26_800" | "BG26_800_G" => {
            minion.deathrattle = Some(Deathrattle {
                attack: 0,
                health: i32::from(copies.get()),
                tier: 1,
                count: 2,
                tribes: vec![Tribe::Beast],
                keywords: vec![Keyword::Taunt],
                ..Deathrattle::default()
            });
        }
        "BGS_018" | "TB_BaconUps_085" => {
            minion.deathrattle = Some(Deathrattle {
                count: 0,
                friendly_effect: Some(FriendlyDeathrattle::BuffBeastsThisCombat {
                    attack: 6 * u16::from(copies.get()),
                    health: 6 * u16::from(copies.get()),
                }),
                ..Deathrattle::default()
            });
        }
        "BG34_Giant_362" | "BG34_Giant_362_G" => {
            minion.deathrattle = Some(Deathrattle {
                count: 0,
                friendly_effect: Some(FriendlyDeathrattle::CastGoldrinnBlessing {
                    count: NonZeroU8::new(2 * copies.get()).unwrap(),
                }),
                ..Deathrattle::default()
            });
        }
        "BG33_884" | "BG33_884_G" => {
            minion.on_friendly_attack = Some(OnFriendlyAttackEffect::RallyWarbandBloodGems {
                gems: NonZeroU8::new(3 * copies.get()).unwrap(),
            });
        }
        "BGS_121" | "TB_BaconUps_165" => {
            minion.has_battlecry = false;
            minion.battlecry_effect = None;
            minion.deathrattle = Some(Deathrattle {
                count: 0,
                friendly_effect: Some(FriendlyDeathrattle::GainRandomElemental { count: copies }),
                ..Deathrattle::default()
            });
        }
        "BG36_854" | "BG36_854_G" | "BG37_016" | "BG37_016_G" => {
            minion.tier = 4;
            minion.has_battlecry = true;
            minion.battlecry_effect = Some(BattlecryEffect::GainHandCards { count: copies });
            minion.deathrattle = Some(Deathrattle {
                count: 0,
                friendly_effect: Some(FriendlyDeathrattle::GainHandCards { count: copies }),
                ..Deathrattle::default()
            });
        }
        "BG31_301" | "BG31_301_G" => {
            minion.has_battlecry = false;
            minion.battlecry_effect = None;
        }
        "BG33_826" | "BG33_826_G" => {
            minion.on_tavern_spell_cast = Some(OnTavernSpellEffect::BuffPirates {
                attack: 3 * u16::from(copies.get()),
                health: 2 * u16::from(copies.get()),
            });
        }
        "BG35_602" | "BG35_602_G" => {
            let step = 3 * u16::from(copies.get());
            let bonus = match minion.on_summon {
                Some(OnSummonEffect::LurkingLeviathan {
                    bonus,
                    step: previous,
                }) if bonus != i32::from(previous) => bonus,
                _ => i32::from(step),
            };
            minion.on_summon = Some(OnSummonEffect::LurkingLeviathan { bonus, step });
        }
        "BG30_129" | "BG30_129_G" => {
            minion.on_excess_summon = Some(OnExcessSummonEffect::BuffWarband {
                attack: 3 * u16::from(copies.get()),
                health: 2 * u16::from(copies.get()),
            });
        }
        "BG30_124" | "BG30_124_G" => {
            minion.on_summon = Some(OnSummonEffect::BuffSelfOnUndeadSummon { scale: copies });
        }
        "BG36_116" | "BG36_116_G" => {
            minion.deathrattle = Some(Deathrattle {
                attack: 1,
                health: 1,
                tier: 1,
                count: copies.get(),
                tribes: vec![Tribe::Aberration],
                friendly_attack_buff: i32::from(copies.get()),
                ..Deathrattle::default()
            });
        }
        "BG36_113" | "BG36_113_G" if !minion.keywords.contains(&Keyword::Taunt) => {
            minion.keywords.push(Keyword::Taunt);
        }
        "BG37_005" | "BG37_005_G" | "BG37_006" | "BG37_006_G" | "BG37_Giant_532"
        | "BG37_Giant_532_G" => {
            if !minion.keywords.contains(&Keyword::Resilient) {
                minion.keywords.push(Keyword::Resilient);
            }
            if matches!(card_id, "BG37_006" | "BG37_006_G") {
                minion.on_attacked = Some(OnAttackedEffect::GainHandCards { count: copies });
            }
        }
        "BG37_008" | "BG37_008_G" => {
            if !minion.keywords.contains(&Keyword::Taunt) {
                minion.keywords.push(Keyword::Taunt);
            }
            if !minion.keywords.contains(&Keyword::Resilient) {
                minion.keywords.push(Keyword::Resilient);
            }
            if minion.combat_mission.is_none() {
                minion.combat_mission = Some(CombatMission {
                    event: CombatMissionEvent::Attacked,
                    remaining: 5,
                    reward: CombatMissionReward::GainHandCards { count: copies },
                });
            }
        }
        "BG37_180" | "BG37_180_G" => {
            if !minion.keywords.contains(&Keyword::DivineShield) {
                minion.keywords.push(Keyword::DivineShield);
            }
            if minion.combat_mission.is_none() {
                minion.combat_mission = Some(CombatMission {
                    event: CombatMissionEvent::FriendlyShieldLost,
                    remaining: 5,
                    reward: CombatMissionReward::GainHandCards {
                        count: NonZeroU8::new(2 * copies.get()).unwrap(),
                    },
                });
            }
        }
        "BG37_042" | "BG37_042_G" if minion.combat_mission.is_none() => {
            minion.combat_mission = Some(CombatMission {
                event: CombatMissionEvent::FriendlyDeath,
                remaining: 15,
                reward: CombatMissionReward::ImproveUndeadAttack {
                    attack: 10 * u16::from(copies.get()),
                },
            });
        }
        "BG37_863" | "BG37_863_G" if minion.combat_mission.is_none() => {
            minion.combat_mission = Some(CombatMission {
                event: CombatMissionEvent::DamageDealt,
                remaining: 15,
                reward: CombatMissionReward::GainHandCards { count: copies },
            });
        }
        "BG37_324" | "BG37_324_G" if minion.combat_mission.is_none() => {
            minion.combat_mission = Some(CombatMission {
                event: CombatMissionEvent::DamageDealt,
                remaining: 40,
                reward: CombatMissionReward::GainHandCards { count: copies },
            });
        }
        "BG37_400" | "BG37_400_G" if minion.combat_mission.is_none() => {
            minion.combat_mission = Some(CombatMission {
                event: CombatMissionEvent::WarbandFilled,
                remaining: 1,
                reward: CombatMissionReward::BuffFriendlyWarband {
                    attack: 2 * u16::from(copies.get()),
                    health: u16::from(copies.get()),
                },
            });
        }
        "BG37_018" | "BG37_018_G" => {
            minion.start_of_combat_rule = Some(StartOfCombatRule::PrototypeBuilder);
        }
        "BG37_Giant_172" | "BG37_Giant_172_G" => {
            minion.start_of_combat_rule = Some(StartOfCombatRule::AdjacentMultiHitShields {
                extra_hits: NonZeroU8::new(if copies.get() > 1 { 3 } else { 2 }).unwrap(),
            });
        }
        "BG37_176" | "BG37_176_G" => {
            if !minion.keywords.contains(&Keyword::DivineShield) {
                minion.keywords.push(Keyword::DivineShield);
            }
            minion.shield_prevented_attack_mult = copies.get();
        }
        "BG37_014" | "BG37_014_G" => {
            minion.deathrattle = Some(Deathrattle {
                count: 0,
                friendly_effect: Some(FriendlyDeathrattle::BuffElementalsByPlayed {
                    base_attack: 3 * u16::from(copies.get()),
                    base_health: 2 * u16::from(copies.get()),
                    per_elemental_attack: 3 * u16::from(copies.get()),
                    per_elemental_health: 2 * u16::from(copies.get()),
                }),
                ..Deathrattle::default()
            });
        }
        "BG37_330" | "BG37_330_G" => {
            minion.deathrattle = Some(Deathrattle {
                count: 0,
                friendly_effect: Some(FriendlyDeathrattle::SummonBeastByTavernSpells {
                    base: 2 * u16::from(copies.get()),
                    per_spell: 2 * u16::from(copies.get()),
                    tier: 1,
                }),
                ..Deathrattle::default()
            });
        }
        "BG37_049" | "BG37_049_G" => {
            minion.on_summon = Some(OnSummonEffect::BuffSummonedAberrationByDiscards {
                base: 3 * u16::from(copies.get()),
                per_discard: 3 * u16::from(copies.get()),
            });
        }
        "BG37_Giant_528" | "BG37_Giant_528_G" => {
            minion.deathrattle = Some(Deathrattle {
                count: 0,
                friendly_effect: Some(FriendlyDeathrattle::BuffDeityByDiscards {
                    base: 3 * u16::from(copies.get()),
                    per_discard: 3 * u16::from(copies.get()),
                }),
                ..Deathrattle::default()
            });
        }
        "BG37_050" | "BG37_050_G" => {
            minion.on_summon = Some(OnSummonEffect::BuffSelfAndDeityOnAberration {
                attack: 2 * u16::from(copies.get()),
                health: u16::from(copies.get()),
            });
        }
        "BG37_876" | "BG37_876_G" => {
            minion.on_friendly_death =
                Some(OnFriendlyDeathEffect::ImproveUndeadAttackOnDeathrattle {
                    attack: 3 * u16::from(copies.get()),
                });
        }
        "BG37_181" | "BG37_181_G" => {
            if !minion.keywords.contains(&Keyword::DivineShield) {
                minion.keywords.push(Keyword::DivineShield);
            }
            minion.on_lose_shield = Some(OnLoseShieldEffect::GainDivineShieldOnOther);
        }
        "BG37_019" | "BG37_019_G" => {
            minion.on_lose_shield = Some(OnLoseShieldEffect::BuffWarband {
                attack: u16::from(copies.get()),
                health: u16::from(copies.get()),
            });
        }
        "BG37_510" | "BG37_510_G" => {
            minion.avenge = Some(Avenge {
                deaths: NonZeroU8::new(4).unwrap(),
                effect: AvengeEffect::DamageHighestHealthEnemyByAttack,
            });
        }
        "BG37_054" | "BG37_054_G" => {
            minion.avenge = Some(Avenge {
                deaths: NonZeroU8::new(3).unwrap(),
                effect: AvengeEffect::BuffDeity {
                    attack: 7 * u16::from(copies.get()),
                    health: 7 * u16::from(copies.get()),
                },
            });
        }
        "BG37_Giant_531" | "BG37_Giant_531_G" => {
            minion.deathrattle = Some(Deathrattle {
                count: 0,
                friendly_effect: Some(FriendlyDeathrattle::GiveMaxStatsToDeity {
                    multiplier: copies,
                }),
                ..Deathrattle::default()
            });
        }
        "BG37_051" | "BG37_051_G" => {
            minion.deathrattle = Some(Deathrattle {
                count: 0,
                friendly_effect: Some(FriendlyDeathrattle::SummonTentaclesWithOwnAttack {
                    count: NonZeroU8::new(2 * copies.get()).unwrap(),
                    attack_multiplier: NonZeroU8::MIN,
                }),
                ..Deathrattle::default()
            });
        }
        "BG37_Giant_894" | "BG37_Giant_894_G" => {
            minion.deathrattle = Some(Deathrattle {
                count: 0,
                friendly_effect: Some(FriendlyDeathrattle::BuffEachTribe {
                    attack: 2 * u16::from(copies.get()),
                    health: 2 * u16::from(copies.get()),
                }),
                ..Deathrattle::default()
            });
        }
        "BG37_Giant_521" | "BG37_Giant_521_G" => {
            // Patch 37.2.2: Timewarped Soldier now only triggers outside combat.
            minion.on_ally_stat_gain = None;
        }
        "BG37_Giant_534" | "BG37_Giant_534_G" => {
            minion.start_of_combat_rule =
                Some(StartOfCombatRule::GainDeityStats { multiplier: copies });
        }
        "BG37_182" | "BG37_182_G" => {
            if !minion.keywords.contains(&Keyword::Taunt) {
                minion.keywords.push(Keyword::Taunt);
            }
            minion.on_attacked = Some(OnAttackedEffect::ShieldOther { count: copies });
        }
        "BG37_Giant_303" | "BG37_Giant_303_G" => {
            // Patch 37.2.2: Avenge (3): Cast Goldrinn's Blessing.
            minion.on_friendly_attack = None;
            minion.avenge = Some(Avenge {
                deaths: NonZeroU8::new(3).unwrap(),
                effect: AvengeEffect::CastGoldrinnBlessing { count: copies },
            });
        }
        "BG37_039" | "BG37_039_G" => {
            let bonus = 12 * u16::from(copies.get());
            minion.on_excess_summon = Some(OnExcessSummonEffect::BuffHighestHealthAlly {
                attack: bonus,
                health: bonus,
            });
        }
        "BG37_034" | "BG37_034_G" => {
            minion.on_bonus_keyword_gained =
                Some(OnBonusKeywordGainedEffect::PlayWarbandBloodGems {
                    count: NonZeroU8::new(2 * copies.get()).unwrap(),
                });
        }
        "BG37_887" | "BG37_887_G" => {
            minion.on_bonus_keyword_gained = Some(OnBonusKeywordGainedEffect::BuffSelf {
                attack: 3 * u16::from(copies.get()),
                health: 4 * u16::from(copies.get()),
            });
        }
        "BG37_888" | "BG37_888_G" => {
            minion.on_bonus_keyword_gained = Some(OnBonusKeywordGainedEffect::BuffWarband {
                attack: 6 * u16::from(copies.get()),
                health: 6 * u16::from(copies.get()),
            });
        }
        "BG34_Giant_680" | "BG34_Giant_680_G" => {
            minion.rally = Some(RallyEffect::GainDivineShieldIfGoldenCount {
                min_golden: NonZeroU8::MIN,
            });
        }
        _ => {}
    }
    if let Some(golden) = &mut minion.golden_upgrade {
        let changes = season_15::card_changes(card_id, true);
        golden.attack = changes.attack.unwrap_or(golden.attack);
        golden.health = changes.health.unwrap_or(golden.health);
        apply_season_15_card_rules(card_id, golden);
    }
}

/// Returns `true` for Season 15 cards whose combat rules are implemented directly in
/// `apply_season_15_card_rules`.
pub fn has_season_15_combat_rule(card_id: &str) -> bool {
    matches!(
        card_id,
        "BG22_402"
            | "BG22_402_G"
            | "BG26_800"
            | "BG26_800_G"
            | "BGS_018"
            | "TB_BaconUps_085"
            | "BG34_Giant_362"
            | "BG34_Giant_362_G"
            | "BG33_884"
            | "BG33_884_G"
            | "BGS_121"
            | "TB_BaconUps_165"
            | "BG36_854"
            | "BG36_854_G"
            | "BG37_016"
            | "BG37_016_G"
            | "BG33_826"
            | "BG33_826_G"
            | "BG35_602"
            | "BG35_602_G"
            | "BG30_129"
            | "BG30_129_G"
            | "BG30_124"
            | "BG30_124_G"
            | "BG36_116"
            | "BG36_116_G"
            | "BG37_005"
            | "BG37_005_G"
            | "BG37_006"
            | "BG37_006_G"
            | "BG37_008"
            | "BG37_008_G"
            | "BG37_180"
            | "BG37_180_G"
            | "BG37_034"
            | "BG37_034_G"
            | "BG37_039"
            | "BG37_039_G"
            | "BG37_042"
            | "BG37_042_G"
            | "BG37_863"
            | "BG37_863_G"
            | "BG37_324"
            | "BG37_324_G"
            | "BG37_400"
            | "BG37_400_G"
            | "BG37_018"
            | "BG37_018_G"
            | "BG37_019"
            | "BG37_019_G"
            | "BG37_Giant_894"
            | "BG37_Giant_894_G"
            | "BG37_Giant_172"
            | "BG37_Giant_172_G"
            | "BG37_176"
            | "BG37_176_G"
            | "BG37_014"
            | "BG37_014_G"
            | "BG37_330"
            | "BG37_330_G"
            | "BG37_049"
            | "BG37_049_G"
            | "BG37_Giant_528"
            | "BG37_Giant_528_G"
            | "BG37_050"
            | "BG37_050_G"
            | "BG37_876"
            | "BG37_876_G"
            | "BG37_887"
            | "BG37_887_G"
            | "BG37_888"
            | "BG37_888_G"
            | "BG37_181"
            | "BG37_181_G"
            | "BG37_182"
            | "BG37_182_G"
            | "BG37_Giant_303"
            | "BG37_Giant_303_G"
            | "BG37_510"
            | "BG37_510_G"
            | "BG37_054"
            | "BG37_054_G"
            | "BG37_Giant_531"
            | "BG37_Giant_531_G"
            | "BG37_051"
            | "BG37_051_G"
            | "BG37_Giant_521"
            | "BG37_Giant_521_G"
            | "BG37_Giant_534"
            | "BG37_Giant_534_G"
            | "BG37_Giant_532"
            | "BG37_Giant_532_G"
            | "BG34_Giant_680"
            | "BG34_Giant_680_G"
            | "BGFYM_000"
            | "BGFYM_000_G"
            | "BGFYM_009"
            | "BGFYM_009_G"
            | "BGFYM_011"
            | "BGFYM_011_G"
    )
}

impl Keyword {
    fn bit(self) -> u16 {
        1 << self as u8
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StartMode {
    /// Execute full Start-of-Combat phase (Sandbox, pre-combat `Combat.start`).
    #[default]
    PreCombat,
    /// Resume from the first logged attack snapshot; skip opening effects already baked in.
    FirstAttackSnapshot,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Minion {
    pub attack: i32,
    pub health: i32,
    pub tier: u8,
    #[serde(default)]
    pub keywords: Vec<Keyword>,
    /// Enchantment-granted keywords (e.g. Toreth's Blessing, Invulnerability) that do not
    /// carry over onto a Reborn copy.
    #[serde(default)]
    pub temporary_keywords: Vec<Keyword>,
    #[serde(default)]
    pub tribes: Vec<Tribe>,
    #[serde(default)]
    pub golden: bool,
    #[serde(default)]
    pub base_attack: Option<i32>,
    #[serde(default)]
    pub base_health: Option<i32>,
    #[serde(default)]
    pub golden_upgrade: Option<Box<Minion>>,
    pub reborn_attack: Option<i32>,
    pub deathrattle: Option<Deathrattle>,
    #[serde(default)]
    pub extra_deathrattles: Vec<Deathrattle>,
    #[serde(default)]
    pub deathrattle_extra_triggers: u8,
    pub avenge: Option<Avenge>,
    pub rally: Option<RallyEffect>,
    pub start_of_combat: Option<StartOfCombat>,
    #[serde(default)]
    pub start_of_combat_rule: Option<StartOfCombatRule>,
    #[serde(default)]
    pub extra_start_of_combat_rule: Option<StartOfCombatRule>,
    #[serde(default)]
    pub taunt_while_shielded: bool,
    pub eternal_knight: Option<EternalKnight>,
    #[serde(default)]
    pub on_reborn: Option<OnRebornEffect>,
    #[serde(default)]
    pub on_summon: Option<OnSummonEffect>,
    #[serde(default)]
    pub on_friendly_attack: Option<OnFriendlyAttackEffect>,
    pub on_attacked: Option<OnAttackedEffect>,
    pub combat_mission: Option<CombatMission>,
    pub on_bonus_keyword_gained: Option<OnBonusKeywordGainedEffect>,
    pub on_excess_summon: Option<OnExcessSummonEffect>,
    #[serde(default)]
    pub on_friendly_death: Option<OnFriendlyDeathEffect>,
    pub on_lose_shield: Option<OnLoseShieldEffect>,
    #[serde(default)]
    pub shield_prevented_attack_mult: u8,
    #[serde(default)]
    pub on_take_damage: Option<OnTakeDamageEffect>,
    #[serde(default)]
    pub on_friendly_kill: Option<OnFriendlyKillEffect>,
    #[serde(default)]
    pub on_ally_stat_gain: Option<OnAllyStatGainEffect>,
    #[serde(default)]
    pub on_friendly_taunt_attacked: Option<OnFriendlyTauntAttackedEffect>,
    #[serde(default)]
    pub on_card_added_to_hand: Option<OnHandAddEffect>,
    #[serde(default)]
    pub on_battlecry_triggered: Option<OnBattlecryEffect>,
    #[serde(default)]
    pub on_tavern_spell_cast: Option<OnTavernSpellEffect>,
    #[serde(default)]
    pub on_self_kill: Option<OnSelfKillEffect>,
    #[serde(default)]
    pub combat_stat_doubler: Option<CombatStatDoubler>,
    #[serde(default)]
    pub tavern_spell_aura: (u16, u16),
    #[serde(default)]
    pub targeted_spell_extra_casts: u8,
    #[serde(default)]
    pub tavern_spell_scaling: Option<(u16, u16)>,
    #[serde(default)]
    pub extra_rally: Option<RallyEffect>,
    #[serde(default)]
    pub deathrattle_scaling: Option<(u16, u16)>,
    #[serde(default)]
    pub deathrattle_warband_scaling: Option<(u16, u16)>,
    #[serde(default)]
    pub other_tribe_attack_aura: Option<(Tribe, u16)>,
    #[serde(default)]
    pub excess_damage_cleave: u8,
    #[serde(default)]
    pub shield_at_6_attack: bool,
    #[serde(default)]
    pub is_beetle: bool,
    #[serde(default)]
    pub is_whelp: bool,
    #[serde(default)]
    pub is_sky_pirate: bool,
    #[serde(default)]
    pub is_fishbait: bool,
    #[serde(default)]
    pub cannot_be_salvaged: bool,
    #[serde(default)]
    pub has_battlecry: bool,
    #[serde(default)]
    pub is_scrapsmith: bool,
    #[serde(default)]
    pub is_automaton: bool,
    #[serde(default)]
    pub is_volumizer: bool,
    #[serde(default)]
    pub is_buddy: bool,
    #[serde(default)]
    pub is_flighty_scout: bool,
    #[serde(default)]
    pub is_brann: bool,
    #[serde(default)]
    pub battlecry_extra_triggers: u8,
    #[serde(default)]
    pub spell_extra_casts: u8,
    #[serde(default)]
    pub remembered_elements: u8,
    #[serde(default)]
    pub sanlayn_scribe: Option<SanlaynScribe>,
    #[serde(default)]
    pub on_blood_gem_effect: Option<OnBloodGemEffect>,
    #[serde(default)]
    pub battlecry_effect: Option<BattlecryEffect>,
    #[serde(default)]
    pub in_hand_soc: Option<InHandStartOfCombat>,
    #[serde(default)]
    pub salvage_slots: Vec<u8>,
    #[serde(default)]
    pub blood_gem_stats_applied: (i32, i32),
    #[serde(default)]
    pub initial_damage: i32,
    /// Geomagus Roogug: whenever a Blood Gem is played on this, play this many on a different ally.
    #[serde(default)]
    pub on_blood_gem: u8,
    /// Devout Hellcaller: after another friendly Demon deals damage, gain +N/+N.
    #[serde(default)]
    pub on_demon_damage: u8,
    /// Fish of N'Zoth: after a different friendly Deathrattle minion dies, gain its Deathrattle N times.
    #[serde(default)]
    pub fish_copies: u8,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SanlaynScribe {
    pub previous_deaths: u32,
    #[serde(default)]
    pub golden: bool,
}

impl SanlaynScribe {
    pub fn stats_per_death(self) -> (i32, i32) {
        if self.golden { (8, 8) } else { (4, 4) }
    }

    pub fn bonus(self) -> (i32, i32) {
        let deaths = i32::try_from(self.previous_deaths).unwrap_or(i32::MAX);
        let (attack, health) = self.stats_per_death();
        (attack.saturating_mul(deaths), health.saturating_mul(deaths))
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum OnBloodGemEffect {
    GainDivineShield,
    BuffOtherMinionsAttack { attack: u16 },
    PlayOnDistinctTribes { count: NonZeroU8 },
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum CombatStatDoubler {
    SelfOnly,
    AdjacentDragons,
    AllDragons,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum OnTavernSpellEffect {
    BuffPirates {
        attack: u16,
        health: u16,
    },
    BuffWarband {
        attack: u16,
        health: u16,
        repeats: NonZeroU8,
    },
    BuffDivineShieldMinions {
        attack: u16,
    },
    ImproveUndeadAttack {
        attack: u16,
    },
    BuffSelfAndDeity {
        attack: u16,
        health: u16,
    },
    BuffWarbandAndDeity {
        attack: u16,
        health: u16,
    },
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum OnSelfKillEffect {
    BuffRandomHand {
        attack: u16,
        health: u16,
    },
    BuffRandomHandWithDeadMaxStats {
        multiplier: NonZeroU8,
        on_attack_only: bool,
    },
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum CombatSecret {
    VenomstrikeTrap { reborn: bool },
    SnakeTrap,
    PackTactics,
    SplittingImage,
    Effigy,
    AutodefenseMatrix { hits: u8 },
    Avenge,
    Redemption { full_health: bool },
    HandOfSalvation,
    Reckoning,
    IceBlock,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum BattlecryEffect {
    BuffOtherTribe {
        tribe: Tribe,
        attack: u16,
        health: u16,
    },
    BuffOtherMinions {
        attack: u16,
        health: u16,
    },
    BuffWhelpsThisGame {
        attack: u16,
        health: u16,
    },
    BuffDeity {
        attack: u16,
        health: u16,
    },
    GainHandCards {
        count: NonZeroU8,
    },
    GainRandomTier6 {
        count: NonZeroU8,
    },
    GainRandomChromadrake {
        count: NonZeroU8,
    },
    NoOp,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum InHandStartOfCombat {
    SummonCopy { double_stats: bool },
}

impl InHandStartOfCombat {
    /// Opening rule for a known card still held when combat begins.
    pub fn for_card(card_id: &str) -> Option<Self> {
        rules::in_hand_soc(card_id)
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum OnRebornEffect {
    SnazzyPhantom { multiplier: NonZeroU8 },
    BarrierBanshee { attack: u16, health: u16 },
    Arfus { multiplier: NonZeroU8 },
    BuffWarband { attack: u16, health: u16 },
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum OnSummonEffect {
    BananaSlamma {
        multiplier: NonZeroU8,
    },
    LurkingLeviathan {
        bonus: i32,
        step: u16,
    },
    BuffSummonedAberrationByDiscards {
        base: u16,
        per_discard: u16,
    },
    BuffSelfAndDeityOnAberration {
        attack: u16,
        health: u16,
    },
    StalwartKodo {
        multiplier: NonZeroU8,
        charges: u8,
    },
    BabyYShaarj {
        attack: u16,
        health: u16,
    },
    ManyWhelps {
        attack: u16,
        health: u16,
    },
    Tamuzo {
        multiplier: NonZeroU8,
    },
    BuffSelfOnUndeadSummon {
        scale: NonZeroU8,
    },
    DeflectOBot {
        attack: u16,
    },
    BuffSummonedTribe {
        tribe: Tribe,
        attack: u16,
        health: u16,
    },
    BuffWarband {
        attack: u16,
        health: u16,
    },
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum OnFriendlyAttackEffect {
    ProdigiousTusker { gems: NonZeroU8 },
    RallyWarbandBloodGems { gems: NonZeroU8 },
    RoaringRecruiter { attack: u16, health: u16 },
    CageGnawer { attack: u16, health: u16 },
    CastGoldrinnBlessing { count: NonZeroU8 },
    RavagingScorpid { attack: u16, health: u16 },
    Deathstrider { repeats: NonZeroU8 },
    Devolitionist { multiplier: NonZeroU8 },
    Eclipsion { charges: u8 },
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum OnAttackedEffect {
    ShieldOther { count: NonZeroU8 },
    GainHandCards { count: NonZeroU8 },
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CombatMission {
    pub event: CombatMissionEvent,
    /// Progress still needed when the scenario starts. Zero means already completed.
    pub remaining: u16,
    pub reward: CombatMissionReward,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CombatMissionEvent {
    Attacked,
    FriendlyShieldLost,
    FriendlyDeath,
    DamageTaken,
    StrikeDamageDealt,
    DamageDealt,
    WarbandFilled,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum CombatMissionReward {
    GainHandCards { count: NonZeroU8 },
    ImproveUndeadAttack { attack: u16 },
    GainDivineShield,
    BuffFriendlyWarband { attack: u16, health: u16 },
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum OnBonusKeywordGainedEffect {
    BuffWarband { attack: u16, health: u16 },
    BuffSelf { attack: u16, health: u16 },
    PlayWarbandBloodGems { count: NonZeroU8 },
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum OnExcessSummonEffect {
    BuffWarband { attack: u16, health: u16 },
    BuffHighestHealthAlly { attack: u16, health: u16 },
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum OnFriendlyDeathEffect {
    RotHideGnoll {
        attack: u16,
    },
    Monstrosity {
        multiplier: NonZeroU8,
    },
    ShadowyConstruct {
        charges: u8,
    },
    ImproveUndeadAttackOnDeathrattle {
        attack: u16,
    },
    BuffSelfOnTribeDeath {
        tribe: Tribe,
        attack: u16,
        health: u16,
    },
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum OnLoseShieldEffect {
    /// Hopebringer: permanently improves this minion's Start-of-Combat buff when a friendly
    /// minion loses Divine Shield (applies in the current fight only if SoC has not fired yet).
    ImprovePendingStartOfCombat {
        attack: u16,
        health: u16,
    },
    GainDivineShieldOnOther,
    BuffWarband {
        attack: u16,
        health: u16,
    },
    ImproveBloodGems {
        attack: u16,
        health: u16,
    },
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum OnTakeDamageEffect {
    BuffSelf {
        attack: u16,
        health: u16,
    },
    BuffRandomHand {
        attack: u16,
        health: u16,
    },
    SummonTauntFledgling {
        attack: u16,
        health: u16,
    },
    ImproveUndeadAttack {
        attack: u16,
    },
    ImproveBloodGems {
        attack: u16,
        charges: u8,
    },
    BuffEachTribe {
        attack: u16,
        health: u16,
        repeats: NonZeroU8,
    },
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum OnFriendlyKillEffect {
    /// Icesnarl the Mighty: after a friendly minion kills an enemy, gain +health.
    BuffSelfHealth { health: u16 },
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum OnAllyStatGainEffect {
    SelfStatsToDeity {
        multiplier: NonZeroU8,
    },
    /// Sinestra: whenever a friendly minion gains Attack in combat, give it +health.
    BuffAttackerHealthOnAttackGain {
        health: u16,
    },
    /// Timewarped Sergeant: after this gains Attack, permanently improve its Deathrattle Health buff by +health.
    ImproveSelfDrHealth {
        health: u16,
    },
    /// Tentacle of C'Thun: after a different friendly minion gains stats, gain +attack/+health.
    BuffSelfOnOtherStatGain {
        attack: u16,
        health: u16,
    },
    /// Mishmash: whenever your Amalgam gains stats, this gains them N times.
    MirrorAmalgamStatGain {
        multiplier: NonZeroU8,
    },
    /// Titanic Guardian: whenever a different minion in hand or board gains Health, gain N× it.
    MirrorOtherHealthGain {
        multiplier: NonZeroU8,
    },
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum OnFriendlyTauntAttackedEffect {
    /// Wandering Treant: whenever a friendly Taunt minion is attacked, give warband +attack/+health.
    BuffWarband { attack: u16, health: u16 },
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum OnHandAddEffect {
    /// The Shadow of Doubt: whenever a card is added to hand, give your Deity +attack/+health.
    BuffDeity { attack: u16, health: u16 },
    /// Timewarped Peggy: whenever a card is added to hand, give your Pirates +attack/+health.
    BuffTribe {
        tribe: Tribe,
        attack: u16,
        health: u16,
    },
    /// Peggy Sturdybone: whenever a card is added to hand, give another friendly Pirate +attack/+health.
    BuffRandomOtherTribe {
        tribe: Tribe,
        attack: u16,
        health: u16,
        repeats: NonZeroU8,
    },
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum OnBattlecryEffect {
    /// Kalecgos, Arcane Aspect: after you trigger a Battlecry, give Dragons +attack/+health.
    BuffTribe {
        tribe: Tribe,
        attack: u16,
        health: u16,
    },
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Tribe {
    Aberration,
    Beast,
    Demon,
    Dragon,
    Elemental,
    Mech,
    Murloc,
    Naga,
    Pirate,
    Quilboar,
    Undead,
    All,
}

impl Tribe {
    pub const ALL: [(Self, &'static str); 12] = [
        (Self::Aberration, "Aberration"),
        (Self::Beast, "Beast"),
        (Self::Demon, "Demon"),
        (Self::Dragon, "Dragon"),
        (Self::Elemental, "Elemental"),
        (Self::Mech, "Mech"),
        (Self::Murloc, "Murloc"),
        (Self::Naga, "Naga"),
        (Self::Pirate, "Pirate"),
        (Self::Quilboar, "Quilboar"),
        (Self::Undead, "Undead"),
        (Self::All, "All"),
    ];

    fn from_catalog(race: &str) -> Option<Self> {
        if race == "MECHANICAL" {
            return Some(Self::Mech);
        }
        Self::ALL
            .iter()
            .find(|(_, name)| name.eq_ignore_ascii_case(race))
            .map(|(tribe, _)| *tribe)
    }

    fn bit(self) -> u16 {
        1 << self as u8
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum StartOfCombat {
    BuffWarband { attack: u16, health: u16 },
    DamageOtherMinions { damage: u16, hits: NonZeroU8 },
    AttackImmediately,
    AttackMultipleTimes { count: NonZeroU8 },
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum StartOfCombatRule {
    PrototypeBuilder,
    MantidQueen {
        rolls_per_tribe: NonZeroU8,
    },
    AdjacentMultiHitShields {
        extra_hits: NonZeroU8,
    },
    GainDeityStats {
        multiplier: NonZeroU8,
    },
    BuffTribe {
        tribe: Tribe,
        attack: u16,
        health: u16,
        other_only: bool,
    },
    BuffNeighborsHealthFromAttack {
        both_neighbors: bool,
    },
    BuffSelfIfFourTribes {
        multiplier: NonZeroU8,
    },
    BeastCombatAttackAura {
        attack: u16,
    },
    BuffRandomTribeAndShield {
        tribe: Tribe,
        attack: u16,
        health: u16,
        count: NonZeroU8,
        other_only: bool,
    },
    CastShinyRing {
        count: NonZeroU8,
    },
    GainHighestHandAttack {
        multiplier: NonZeroU8,
    },
    GainAllHandStats {
        multiplier: NonZeroU8,
    },
    DiremuckSummon {
        count: NonZeroU8,
    },
    DestroyAndSaveForDeathrattle {
        both_neighbors: bool,
    },
    CopyLeftmostDeathrattles {
        count: NonZeroU8,
        copies_per_dr: NonZeroU8,
    },
    TransformIntoTeammateHighestHealth {
        golden: bool,
    },
    /// Timewarped Chameleon: transform into a copy (or Golden copy) of the minion to the left.
    TransformIntoLeftMinion {
        golden: bool,
    },
    /// Timewarped Hag (`BG34_Giant_342`): give right Undead (or adjacent Undead when golden)
    /// Reborn and "This is Reborn with full Health and enchantments".
    GrantUndeadFullReborn {
        both_neighbors: bool,
    },
    GrantDeathrattle {
        tribe: Option<Tribe>,
        other_only: bool,
        kind: GrantedDeathrattleKind,
    },
    /// Jaws of Death: trigger this minion's Deathrattles.
    TriggerOwnDeathrattles,
    /// Admiration: gain the Attack of the minion to the left.
    GainLeftNeighborAttack,
    /// Doppelganger: summon a copy of this minion.
    SummonExactCopy,
    /// Hostility / Resistance / Transcendence / Timewarped Ultralisk: multiply this minion's stats.
    MultiplyOwnStats {
        attack_mult: NonZeroU8,
        health_mult: NonZeroU8,
    },
    /// Timewarped Dragonling: give self and neighbors stats equal to multiplier * Tavern Tier.
    BuffSelfAndNeighborsByTier {
        multiplier: NonZeroU8,
    },
    /// Timewarped Immortal: gain stats of adjacent minions (x multiplier).
    GainAdjacentStats {
        multiplier: NonZeroU8,
    },
    /// Timewarped Ragnaros: deal multiplier * this minion's Attack to highest-Health enemy.
    DamageHighestHealthEnemyByAttack {
        multiplier: NonZeroU8,
    },
    /// Timewarped Stone Drake: gain logged sold-minion stats (+attack/+health).
    BuffSelf {
        attack: u16,
        health: u16,
    },
    /// Timewarped Hawkstrider: trigger all friendly Deathrattles `repeats` times.
    TriggerAllFriendlyDeathrattles {
        repeats: NonZeroU8,
    },
    /// Timewarped Mythrax: gain stats of up to `count` friendly minions of different types (x multiplier).
    GainDistinctTribeStats {
        count: NonZeroU8,
        multiplier: NonZeroU8,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StartPhase {
    Anomaly,
    Trinket,
    QuestReward,
    TavernSpell,
    HeroPower,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum BrukanElement {
    Fire,
    Earth,
    Water,
    Lightning,
}

impl BrukanElement {
    pub fn bit(self) -> u8 {
        1 << (self as u8)
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum GrantedDeathrattleKind {
    NoOp,
    FlourishingFrostling,
    SkyPirateFromOwnAttack,
    BuffWarbandPermanent { attack: u16, health: u16 },
    SummonAutomaton { golden: bool },
    SummonScallywag { golden: bool },
    SkyPirate { golden: bool },
    Leapfrogger { attack: u16, health: u16 },
    SummonNightmare { golden: bool },
    GrantNightmare { golden: bool },
    Replicator { golden: bool },
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum SpaceSummon {
    Tentacle { stats: i32 },
    TauntBeetle,
    DiremuckMurloc,
    HighestStatCopy { by_health: bool },
    LockAndLoadSaved { saved_idx: u8 },
    SavedExactCopy { saved_idx: u8 },
    AncestralAutomaton { bonus: (i32, i32) },
    PrototypeAutomaton { builder_serial: u16 },
    Amalgam5050,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum SideStartEffect {
    // Hero Powers
    AllWillBurn {
        attack: u16,
    },
    SwattingInsects,
    WaxWarband {
        attack: u16,
        health: u16,
    },
    EmbraceTheElements {
        element: BrukanElement,
    },
    RapidReanimation {
        slot: NonZeroU8,
    },
    EmbraceYourRage,
    GloriousGloop {
        slot: NonZeroU8,
        golden: bool,
    },
    // Quest Rewards
    RighteousCharge,
    EvilTwin,
    StaffOfOrigination {
        attack: u16,
        health: u16,
    },
    StolenGold,
    // Trinkets & Spells
    BuffWarband {
        attack: u16,
        health: u16,
    },
    CopyLeftmost,
    MakeHighestTierTribeGolden {
        tribe: Tribe,
    },
    DoubleLeftmostAttack,
    SetRandomEnemyHealthToOne,
    LeftmostGainNearestEnemyStats,
    TriggerAllFriendlyDeathrattles,
    TriggerRylakDeathrattles,
    SummonGoldenFish,
    SoulFermenter,
    GiveEdgesKeyword {
        tribe: Option<Tribe>,
        keyword: Keyword,
    },
    GiveLeftmostTribeShield {
        tribe: Tribe,
        count: NonZeroU8,
    },
    GiveRandomTribeKeyword {
        tribe: Tribe,
        keyword: Keyword,
        count: NonZeroU8,
    },
    GiveRallyMinionsShield,
    SetHealthHalfAttack,
    SetDragonsAttackToHighest,
    TripleNoTypeStats,
    DoubleEdgesTribeStats {
        tribe: Tribe,
    },
    DoubleLowestAttackStats {
        count: NonZeroU8,
    },
    DoubleRivendareHealth,
    PlayBloodGemsAll {
        count: NonZeroU8,
    },
    BuffTribe {
        tribe: Tribe,
        attack: u16,
        health: u16,
    },
    BuffDistinctTribes {
        attack: u16,
        health: u16,
    },
    GrantDeathrattle {
        tribe: Option<Tribe>,
        limit: Option<NonZeroU8>,
        kind: GrantedDeathrattleKind,
    },
    BuffMurlocsWithHighestHandAttack,
    LeftmostGainHighestHandStats,
    CrochetedSungill {
        attack: u16,
        health: u16,
    },
    QueueSpaceSummon {
        summon: SpaceSummon,
    },
    MagnetizeAllMechs {
        attack: i32,
        health: i32,
    },
    ShipInABottle,
    SummonTeammateHighestHealth,
    GiveFacelessConvertersReborn,
    GiveEternalKnightsTauntAndReborn,
}

impl SideStartEffect {
    pub fn phase(self) -> StartPhase {
        match self {
            Self::AllWillBurn { .. }
            | Self::SwattingInsects
            | Self::WaxWarband { .. }
            | Self::EmbraceTheElements { .. }
            | Self::RapidReanimation { .. }
            | Self::EmbraceYourRage
            | Self::GloriousGloop { .. } => StartPhase::HeroPower,
            Self::RighteousCharge
            | Self::EvilTwin
            | Self::StaffOfOrigination { .. }
            | Self::StolenGold => StartPhase::QuestReward,
            _ => StartPhase::Trinket,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct CombatAura {
    pub all_attack: i32,
    pub all_health: i32,
    pub undead_attack: i32,
    pub tier3_or_lower_attack: i32,
    pub tier3_or_lower_health: i32,
    pub sky_pirate_attack: i32,
    pub volatile_venom: bool,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum RallyEffect {
    StripTauntAndReborn,
    GainTargetAttack {
        multiplier: NonZeroU8,
    },
    DamageTargetAndNeighbors {
        both_neighbors: bool,
    },
    GainAttack {
        attack: u16,
    },
    BuffOtherMinions {
        attack: u16,
        health: u16,
    },
    /// Yrel / Timewarped Collector: gain Divine Shield (conditionally on golden count).
    GainDivineShield,
    GainDivineShieldIfGoldenCount {
        min_golden: NonZeroU8,
    },
    GrantMurlocsVenomous {
        count: NonZeroU8,
    },
    PlayBloodGems {
        count: NonZeroU8,
        other_minions: bool,
    },
    ImproveBloodGems {
        attack: u16,
        health: u16,
    },
    SummonBats {
        count: NonZeroU8,
    },
    SummonTastyLobster {
        golden: bool,
    },
    MightyDragonbreath {
        repeats: NonZeroU8,
    },
    /// Jailbird Juggernaut: summon a Golem with N× this minion's stats to attack the target first.
    SummonAttackingGolem {
        multiplier: NonZeroU8,
    },
    /// The Last One Standing: buff 1 friendly minion of each type and improve.
    BuffEachTribeAndImprove {
        attack: u16,
        health: u16,
        step_attack: u16,
        step_health: u16,
        repeats: NonZeroU8,
    },
    /// Seafloor Recruiter: cast Chef's Choice on the minion to the right (add random same-type minion).
    CastChefsChoiceOnRight {
        repeats: NonZeroU8,
    },
    /// C'Thrax Wrecker: give your Deity +attack/+health.
    BuffDeity {
        attack: u16,
        health: u16,
    },
    /// Apexis Guardian: Magnetize N random Volumizers to other friendly Mechs.
    MagnetizeVolumizer {
        count: NonZeroU8,
    },
    /// Whelp Watcher: summon an attacking Whelp with these stats.
    SummonAttackingWhelp {
        attack: u16,
        health: u16,
    },
    /// Monstrous Macaw: trigger left-most friendly Deathrattle (and left-most Battlecry with Macaw Portrait).
    TriggerLeftmostDeathrattle {
        repeats: NonZeroU8,
    },
    /// Timewarped Greenskeeper: trigger right-most friendly Battlecry and Deathrattle.
    TriggerRightmostBattlecryAndDeathrattle {
        repeats: NonZeroU8,
    },
    /// Roadboar / Bigwig Bandit / Consanguinity: add `count` non-minion cards to hand.
    GainHandCards {
        count: NonZeroU8,
    },
    /// Timewarped Breakout: get a Lockbox only if the owner does not already hold one.
    GainLockbox,
    /// Bronze Timewalker: add `count` random Chromadrakes to hand.
    GainRandomChromadrake {
        count: NonZeroU8,
    },
    /// Highkeeper Ra: add `count` random Tier 6 minions to hand.
    GainRandomTier6 {
        count: NonZeroU8,
    },
    /// Charisma: add `count` random minion of most common type to hand.
    GainMostCommonTribe {
        count: NonZeroU8,
    },
    /// Blue Whelp: Tavern spells give +attack/+health this game.
    ImproveTavernSpells {
        attack: u16,
        health: u16,
    },
    /// Stomping Stegodon: give other Beasts +attack and this Rally.
    BuffBeastAttackAndGrantRally {
        attack: u16,
    },
    /// Timewarped Guard: give `count` different friendly minions Divine Shield.
    GrantOtherDivineShield {
        count: NonZeroU8,
    },
    /// Timewarped Sea Glass: multiply this minion's stats (`charges` times per combat).
    MultiplyOwnStats {
        multiplier: NonZeroU8,
        charges: u8,
    },
    /// Timewarped Nest Swarmer: buff Beetles and summon `count` Beetles.
    SummonBeetles {
        count: NonZeroU8,
        buff_attack: u16,
        buff_health: u16,
    },
    /// Non-combat Rally (e.g. Refresh Fodder).
    NoOp,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Avenge {
    pub deaths: NonZeroU8,
    pub effect: AvengeEffect,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum AvengeEffect {
    DivineShield,
    ShieldAndAttack {
        attacks: NonZeroU8,
    },
    SummonEternalKnight(EternalKnight),
    Reborn,
    TauntAndReborn,
    BuffSelf {
        attack: u16,
        health: u16,
    },
    BuffTribe {
        tribe: Tribe,
        attack: u16,
        health: u16,
    },
    BuffAdjacent {
        attack: u16,
        health: u16,
    },
    ShareAttack {
        targets: NonZeroU8,
        repeats: NonZeroU8,
    },
    /// Deathly Striker: add `count` random Undead to hand, tagged for this unit's Deathrattle.
    DeathlyStriker {
        count: NonZeroU8,
    },
    /// Grave Narrator: teammate hand add (no direct effect on this board).
    TeammateGainCard,
    /// Bristlebach: play `gems` Blood Gems on all friendly Quilboar (or all allies with Bristlebach Portrait).
    PlayBloodGemsOnQuilboars {
        gems: NonZeroU8,
    },
    /// Drustfallen Butcher / Mothership: add `count` cards to hand.
    GainHandCards {
        count: NonZeroU8,
    },
    /// Deathrattle: deal 1 damage 3 times; any enemy surviving with >= 3 dmg takes extra hits.
    DamageHighestHealthEnemyByAttack,
    BuffDeity {
        attack: u16,
        health: u16,
    },
    /// Lichling Hoarder: add `count` plain copy of a starting warband minion to hand.
    GainStartingCopy {
        count: NonZeroU8,
    },
    /// Incubation Researcher: add `count` random Chromadrakes to hand.
    GainRandomChromadrake {
        count: NonZeroU8,
    },
    /// Timewarped Geomancer: add a Blood Gem to hand and improve Blood Gems +attack/+health.
    ImproveBloodGemsAndGainCard {
        attack: u16,
        health: u16,
    },
    /// Timewarped Cage Gnawer (Patch 37.2.2): Avenge (3): Cast Goldrinn's Blessing.
    CastGoldrinnBlessing {
        count: NonZeroU8,
    },
    /// Non-combat Avenge (e.g. Timewarped Recycler max gold).
    NoOp,
}

#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EternalKnight {
    pub previous_deaths: u32,
    #[serde(default)]
    pub golden: bool,
    #[serde(default)]
    pub undead_attack_bonus: u32,
}

impl EternalKnight {
    fn stats_per_death(self) -> (i32, i32) {
        if self.golden { (8, 4) } else { (4, 2) }
    }

    fn bonus(self) -> (i32, i32) {
        let deaths = i32::try_from(self.previous_deaths).unwrap_or(i32::MAX);
        let (attack, health) = self.stats_per_death();
        let undead_attack = i32::try_from(self.undead_attack_bonus).unwrap_or(i32::MAX);
        (
            attack.saturating_mul(deaths).saturating_add(undead_attack),
            health.saturating_mul(deaths),
        )
    }
}

impl AvengeEffect {
    pub fn grants_reborn(self) -> bool {
        matches!(self, Self::Reborn | Self::TauntAndReborn)
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Deathrattle {
    pub summoned_knight: Option<EternalKnight>,
    pub friendly_effect: Option<FriendlyDeathrattle>,
    #[serde(default)]
    pub destroy_killer: bool,
    #[serde(default)]
    pub tribes: Vec<Tribe>,
    pub attack: i32,
    pub health: i32,
    pub tier: u8,
    pub count: u8,
    #[serde(default)]
    pub keywords: Vec<Keyword>,
    #[serde(default)]
    pub friendly_attack_buff: i32,
    pub summoned_deathrattle: Option<Box<Deathrattle>>,
    #[serde(default)]
    pub attack_immediately: bool,
}

impl Default for Deathrattle {
    fn default() -> Self {
        Self {
            summoned_knight: None,
            friendly_effect: None,
            destroy_killer: false,
            tribes: Vec::new(),
            attack: 1,
            health: 1,
            tier: 1,
            count: 1,
            keywords: Vec::new(),
            friendly_attack_buff: 0,
            summoned_deathrattle: None,
            attack_immediately: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum FriendlyDeathrattle {
    BuffDeityByDiscards {
        base: u16,
        per_discard: u16,
    },
    GiveMaxStatsToDeity {
        multiplier: NonZeroU8,
    },
    SummonTentaclesWithOwnAttack {
        count: NonZeroU8,
        attack_multiplier: NonZeroU8,
    },
    BuffEachTribe {
        attack: u16,
        health: u16,
    },
    BuffElementalsByPlayed {
        base_attack: u16,
        base_health: u16,
        per_elemental_attack: u16,
        per_elemental_health: u16,
    },
    SummonBeastByTavernSpells {
        base: u16,
        per_spell: u16,
        tier: u8,
    },
    ImproveUndeadAttack {
        attack: u16,
    },
    BuffWarband {
        attack: u16,
        health: u16,
    },
    BuffUndead {
        attack: u16,
        health: u16,
    },
    GrantKeyword {
        tribe: Tribe,
        keyword: Keyword,
        count: NonZeroU8,
    },
    ImproveBloodGems {
        attack: u16,
        health: u16,
    },
    BuffRandomTribe {
        tribe: Tribe,
        attack: u16,
        health: u16,
    },
    GiveOwnAttackToRandomAlly,
    GiveOwnMaxHealthToRandomAlly,
    SummonGolemWithOwnStats,
    SummonGolemWithDoubleOwnStats,
    SummonBeetles {
        count: NonZeroU8,
        taunt: bool,
        buff_attack: u16,
        buff_health: u16,
    },
    BuffBeastsThisCombat {
        attack: u16,
        health: u16,
    },
    CastGoldrinnBlessing {
        count: NonZeroU8,
    },
    /// Tasty Lobster: give a random friendly Beast +(2/4)*(level+1)/+(1/2)*(level+1) and improve future lobsters.
    TastyLobster {
        golden: bool,
    },
    /// Deathly Striker: summon Undead previously added to hand by this minion's Avenge.
    SummonStrikerHand,
    /// Sneed's New Shredder / Bassgill: summon highest-Health minion(s) from hand.
    SummonHighestHealthFromHand {
        count: NonZeroU8,
        give_divine_shield: bool,
        #[serde(default)]
        murloc_only: bool,
    },
    /// Ghastcoiler: summon `count` random Deathrattle minions from the active pool.
    SummonRandomDeathrattle {
        count: NonZeroU8,
    },
    /// Drifting Sacrifice: give your Deity +attack/+health (unawakened or awakened).
    BuffDeity {
        attack: u16,
        health: u16,
    },
    /// Elementium Squirrel Bomb: deal `damage_per_mech` to a random enemy per friendly Mech that died this combat.
    ElementiumSquirrelBomb {
        damage_per_mech: u16,
    },
    /// Spirit of Air: grant `keyword` (or all of Windfury/DS/Taunt) to `count` random friendly minions.
    GrantWindfuryShieldTaunt {
        count: NonZeroU8,
    },
    /// Sr. Tomb Diver: make `count` right-most non-Golden friendly minions Golden.
    MakeRightmostGolden {
        count: NonZeroU8,
    },
    /// Mawsworn Soulkeeper: summon `count` random Undead from the active pool.
    SummonRandomUndead {
        count: NonZeroU8,
    },
    /// Stitched Salvager: resummon exact copies saved by this minion's Start-of-Combat effect.
    SalvagerResummon,
    /// Scallywag: summon `count` attacking Sky Pirate(s) (`1/1` or `2/2` golden).
    SummonSkyPirate {
        count: NonZeroU8,
        golden: bool,
    },
    /// Bronze Steward: give other friendly minions of `tribe` +attack/+health.
    BuffOtherTribe {
        tribe: Tribe,
        attack: u16,
        health: u16,
    },
    /// Burgeoning Whelp: give your Whelps +attack/+health this game.
    BuffWhelpsThisGame {
        attack: u16,
        health: u16,
    },
    /// Apexis Guardian: Magnetize `count` random Volumizers to other friendly Mechs.
    MagnetizeVolumizer {
        count: NonZeroU8,
    },
    /// Brann's Epic Egg: summon and get `count` random Battlecry minions.
    SummonRandomBattlecryAndGet {
        count: NonZeroU8,
    },
    /// Festergut: summon and get `count` random Undead Creations.
    SummonRandomUndeadCreationAndGet {
        count: NonZeroU8,
    },
    /// Spirit Raptor: replay remembered Bru'kan Elements `repeats` times.
    ReplayRememberedElements {
        repeats: NonZeroU8,
    },
    /// Showy Cyclist: buff friendly Naga scaled by `spells_cast_this_game / 3`.
    ShowyCyclist {
        base_attack: u16,
        base_health: u16,
    },
    /// Faceless Converter: buff friendly Deity scaled by `1 + tavern_spells_cast_this_game`.
    FacelessConverter {
        base_attack: u16,
        base_health: u16,
    },
    /// Auto Assembler: summon `count` (Golden) Ancestral Automatons.
    SummonAutomaton {
        count: NonZeroU8,
        golden: bool,
    },
    /// Spiked Savior: give your minions +health and deal `damage` to them (`repeats` times).
    DamageAllAndBuffHealth {
        health: u16,
        damage: u16,
        repeats: NonZeroU8,
    },
    /// Kaboom Bot: deal `damage` (+ Kaboom Bot Portrait bonus) to a random enemy minion `bombs` times.
    KaboomBot {
        damage: u16,
        bombs: NonZeroU8,
    },
    /// Impulsive Trickster: give own max Health to a random ally (or adjacent allies with Impulsive Portrait), `repeats` times.
    ImpulsiveTrickster {
        repeats: NonZeroU8,
    },
    /// Exceptional Caretaker: give all other friendly minions +attack/+health.
    BuffOtherMinions {
        attack: u16,
        health: u16,
    },
    /// Frosty Globe: summon a Flourishing Frostling.
    FlourishingFrostling,
    /// Flagbearing: summon a (Golden) Scallywag.
    SummonScallywag {
        golden: bool,
    },
    /// Rescue Bot / Firescale Hoarder / N'raqi Sapper / Captain Cookie / Mystic Essence: add `count` cards to hand.
    GainHandCards {
        count: NonZeroU8,
    },
    /// Timewarped Breakout / Locked-up Mutineer: get a Lockbox only if the owner does not already hold one.
    GainLockbox,
    /// Conveyor Construct: add `count` random Magnetic Volumizers to hand.
    GainRandomVolumizer {
        count: NonZeroU8,
    },
    /// Highkeeper Ra: add `count` random Tier 6 minions to hand.
    GainRandomTier6 {
        count: NonZeroU8,
    },
    /// Gentle Djinni: add random Elementals from the combat shop pool.
    GainRandomElemental {
        count: NonZeroU8,
    },
    /// Draconic Warden: add `count` random Chromadrakes to hand.
    GainRandomChromadrake {
        count: NonZeroU8,
    },
    /// Friendly Geist / Dark Puppeteer: Tavern spells give +attack/+health this game.
    ImproveTavernSpells {
        attack: u16,
        health: u16,
    },
    /// Timewarped Radio Star: add `count` full-health copy of enemy killer to hand.
    CopyKillerToHand {
        count: NonZeroU8,
    },
    /// Tide Raiser: cast Shifting Tide on adjacent minion(s).
    CastShiftingTideOnAdjacent {
        both_neighbors: bool,
    },
    /// Selfless Hero: give `count` random friendly minions Divine Shield.
    GainDivineShield {
        count: NonZeroU8,
    },
    /// Sneed's Old Shredder: summon a random Tier 5/Legendary shop minion.
    SummonRandomLegendary,
    /// Replicate (Sneed's Hero Power): summon a random minion from a Tier lower.
    SummonLowerTier,
    /// Timewarped Leapfrogger: give a friendly Beast +attack/+health and this Deathrattle.
    Leapfrogger {
        attack: u16,
        health: u16,
    },
    /// Awakened Y'Shaarj: summon the first `count` Aberrations that died this combat at max stats.
    SummonDeadAberrations {
        count: NonZeroU8,
    },
    /// Kangor's Apprentice: summon plain copies of the first `count` friendly Mechs that died this combat.
    SummonFirstDeadMechs {
        count: NonZeroU8,
    },
    /// Timewarped Warghoul: trigger an adjacent minion's Deathrattle (or both adjacent), except Timewarped Warghoul.
    TriggerAdjacentDeathrattles {
        both_neighbors: bool,
    },
    /// Rylak Metalhead / Timewarped Rylak: trigger Battlecry of an adjacent minion (or both adjacent).
    TriggerAdjacentBattlecry {
        both_neighbors: bool,
    },
    /// Golden Timewarped Rylak: trigger Battlecries of adjacent minions twice.
    TriggerAdjacentBattlecryTwice,
    /// Three Lil' Quilboar: play Blood Gems on all friendly Quilboar.
    PlayBloodGemsOnQuilboars {
        gems: NonZeroU8,
    },
    /// Timewarped Nightmare: give a different friendly Undead "Deathrattle: Summon a Timewarped Nightmare."
    GrantUndeadNightmare {
        golden: bool,
    },
    /// Timewarped Replicator: discard your 2 right-most hand cards to summon a Timewarped Replicator.
    DiscardTwoSummonReplicator {
        golden: bool,
    },
    /// Timewarped Trickster: give this minion's maximum Attack and Health to another friendly minion.
    GiveMaxStatsToRandomAlly {
        repeats: NonZeroU8,
    },
    /// Timewarped Icky Imp: summon `count` Imps with this minion's maximum stats.
    SummonImpsWithOwnMaxStats {
        count: NonZeroU8,
    },
    /// Timewarped Caretaker: summon `count` 1/1 Skeletons; overflow gives Undead +attack this game.
    SummonSkeletonsOverflowUndeadAttack {
        count: NonZeroU8,
        attack: u16,
    },
    /// Timewarped Tide Razor: summon and get `count` random minions of `tribe`.
    SummonRandomTribeAndGet {
        tribe: Tribe,
        count: NonZeroU8,
    },
    /// Shifty Snake / Grave Narrator: teammate hand add (no direct effect on this board).
    TeammateGainCard,
    /// Non-combat Deathrattle (e.g. Refresh/Tavern-spell enchantment) that still fires DR hooks.
    NoOp,
}

/// The Deity a player's Secret Deity awakens.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DeityKind {
    /// After this awakens, its stats (doubled when golden) are split among the other minions.
    CThun,
    /// Deathrattle: summon the first 2 (golden: 4) Aberrations that died this combat with their
    /// maximum stats, Deities excepted.
    YShaarj,
    /// Awakening threshold is known from the 37.2 preview. Combat ability requires the live card.
    NZoth,
}

impl DeityKind {
    pub const fn awakening_threshold(self) -> u8 {
        match self {
            Self::CThun | Self::YShaarj => 4,
            Self::NZoth => 3,
        }
    }
}

/// Secret Deity: after `remaining` more friendly Aberrations die this combat, the Deity
/// awakens with the stored stats at the position specified by the combat rules.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Deity {
    pub kind: DeityKind,
    #[serde(default)]
    pub golden: bool,
    pub remaining: u8,
    pub attack: i32,
    pub health: i32,
}

pub const MAX_SIDE_START_EFFECTS: usize = 12;

/// Hero powers, anomalies and rewards that change every fight of one warband.
#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CombatEffects {
    /// Explicit opt-in for preview rules until the live 37.2 build has been verified.
    pub season_15: bool,
    /// Blessed or Blighted? for a warband supplied before opening effects.
    pub blessed_or_blighted: bool,
    /// Anomalous Twin for a warband supplied before opening effects.
    pub anomalous_twin: bool,
    /// Wingmen for a scenario that starts before opening effects.
    pub wingmen: bool,
    /// Fragrant Phylactery selects a target at combat start or resumes with a logged carrier.
    pub fragrant_phylactery: Option<FragrantPhylactery>,
    /// Tentacular still has a Tentacle of this size to summon when a slot is available.
    pub tentacular: Option<NonZeroI32>,
    /// Extra triggers for every Deathrattle (Echoes of Argus, Turbulent Tombs).
    pub extra_deathrattle_triggers: u8,
    /// Gilnean War Horn: Battlecries triggered in combat trigger extra times.
    pub extra_battlecry_triggers: u8,
    /// Rallying Cry: Rallies trigger extra times.
    pub extra_rally_triggers: u8,
    /// Glory of Combat: a friendly minion that kills an enemy gains this much Attack.
    pub attack_per_kill: u16,
    /// Sprout It Out!: minions summoned in combat gain +1/+2 and Taunt.
    pub sprout: bool,
    /// Deathly Phylactery: number of first-Deathrattle extra-trigger charges remaining.
    pub deathly_phylactery_charges: u8,
    /// Slamma Sticker: number of trinkets doubling summoned Beasts' Attack in combat.
    pub slamma_sticker_count: u8,
    /// Boon of Beetles: remaining Taunt Beetles to summon when board space opens.
    pub boon_of_beetles: u8,
    /// Lionfish Portrait: whenever a friendly Beast attacks, give it +4/+2 per stack.
    pub lionfish_portrait_count: u8,
    /// Jar o' Gems: after a friendly Quilboar attacks, play 1 Blood Gem on all friendly Quilboars per stack.
    pub jar_o_gems_count: u8,
    /// Diremuck Forager (`BG27_556pe`): remaining highest-Attack Murlocs to summon from hand when space opens.
    pub diremuck_summons: u8,
    /// Valdrakken Wind Chimes: extra times your Start of Combat effects trigger.
    pub soc_extra_triggers: u8,
    /// Promo Portrait: extra times your first Start of Combat effect triggers.
    pub first_soc_extra_triggers: u8,
    /// Ordered Start-of-Combat side effects executed when running in `StartMode::PreCombat`.
    pub start_effects: [Option<SideStartEffect>; MAX_SIDE_START_EFFECTS],
    pub start_effect_phases: [Option<StartPhase>; MAX_SIDE_START_EFFECTS],
    pub start_effects_len: u8,
    /// Global / tribe / tier static combat auras and Volatile Venom.
    pub combat_aura: CombatAura,
    /// Belcher Portrait: whenever a friendly minion loses Venomous, give it +atk/+hp.
    pub belcher_portrait_bonus: (u16, u16),
    /// Tiger Carving: whenever a friendly minion takes damage, give another ally +atk/+hp.
    pub tiger_carving_bonus: (u16, u16),
    /// Mug of the Sire: whenever a summon overflows a full board, give minions +Attack.
    pub overflow_attack_buff: u16,
    /// Fang Anklet: whenever a Beast is summoned, give it +atk/+hp.
    pub fang_anklet_bonus: (u16, u16),
    /// Mama Bear Sticker: whenever a Beast is summoned, give it +N/+N.
    pub mama_bear_beasts: u16,
    /// Bassgill Portrait: after a Murloc is summoned in combat, give it Divine Shield.
    pub bassgill_portrait: bool,
    /// Blingtron's Sunglasses: after a Mech is summoned in combat, give a friendly Mech Divine Shield.
    pub blingtron_sunglasses: bool,
    /// Reinforced Shield: whenever a minion is summoned, give it Divine Shield (N charges).
    pub reinforced_shield_charges: u8,
    /// Twin Sky Lanterns: queue copies of the first minion summoned in combat when space opens.
    pub twin_lanterns_charges: u8,
    /// Tumbling Disaster: whenever a minion is summoned in combat, give it +atk/+hp.
    pub tumbling_disaster_bonus: (u16, u16),
    /// Tumbling Disaster Avenge (4) stacks (each increments `tumbling_disaster_bonus` by +1/+1).
    pub tumbling_disaster_avenge_stacks: u8,
    /// Alliance Keychain: first time a friendly minion dies, give its max stats to N random allies.
    pub first_death_share_stats: u8,
    /// Blood Golem Sticker: whenever a friendly Quilboar dies, summon a Golem with its Blood Gem stats.
    pub blood_golem_sticker: bool,
    /// Eternal Portrait: after a friendly Undead dies, Eternal Knights gain +atk/+hp.
    pub eternal_portrait_undead_buff: (u16, u16),
    /// Ritual Dagger: after a friendly Deathrattle minion dies, give it +5/+5.
    pub ritual_dagger: bool,
    /// Scrapsmith Portrait: after a friendly Taunt dies, play a Blood Gem on Scrapsmiths.
    pub scrapsmith_portrait: bool,
    /// Snarky Portrait: whenever a Fishbait dies, give Beasts +N/+N and improve by +4/+4.
    pub snarky_portrait_bonus: u16,
    /// S'Thara Sticker: after last minion dies, summon first dead Demon at max stats.
    pub sthara_sticker: bool,
    /// Boom Controller: when space opens, summon exact copy of first dead Mech.
    pub boom_controller: bool,
    /// Evil Experiment: after Deity awakens, give it Reborn.
    pub evil_experiment: bool,
    /// Mechagon Adapter: after a friendly Mech loses Divine Shield, re-grant it (charges).
    pub mechagon_adapter_charges: u8,
    /// Blood Amulet: after triggering a Deathrattle, play permanent Blood Gem on 3 random allies.
    pub blood_amulet_count: u8,
    /// Thornspike Pauldron: after triggering a Deathrattle, Blood Gems give extra +2/+1 per stack.
    pub thornspike_pauldron_count: u8,
    /// Unholy Sanctum: after triggering a Deathrattle, give right-most minion +atk/+hp.
    pub unholy_sanctum_bonus: (u16, u16),
    /// Trusty Crowbar: whenever you get a Pirate, give left-most minion +N/+N.
    pub trusty_crowbar_buff: u16,
    /// Dragon Skull: whenever you trigger a Battlecry, give left/right-most minions +N/+N.
    pub dragon_skull_buff: u16,
    /// Conductor Portrait: whenever you discard a card, play Blood Gem on all minions.
    pub conductor_portrait: bool,
    /// Side-level Avenge effects (Broodmother, Boom Squad, Stable Amalgamation, Trinkets).
    pub side_avenges: [Option<SideAvenge>; 6],
    pub side_avenge_len: u8,
    /// All-Purpose Kibble: whenever a friendly Beast attacks, give it +N Attack and improve by `4 * kibble_stacks`.
    pub kibble_beast_attack: u16,
    pub kibble_stacks: u8,
    /// Ceremonial Sword: whenever a friendly minion attacks, give it +N Attack.
    pub ceremonial_sword_attack: u16,
    /// Faerie Dragon Scale: whenever a friendly Dragon attacks, give it Divine Shield (N charges).
    pub faerie_dragon_scale_charges: u8,
    /// Deathtouch Apple: after a friendly Undead is Reborn, give it Reborn (N charges).
    pub deathtouch_apple_charges: u8,
    /// Deathwhisper Sticker: after a friendly minion is Reborn, give your minions +atk/+hp.
    pub deathwhisper_sticker_bonus: (u16, u16),
    /// Bewitched Ribbon: whenever you cast a spell in combat, give your minions +atk/+hp.
    pub bewitched_ribbon_bonus: (u16, u16),
    /// Dragon's Eye: your Dragons' Battlecries trigger an extra time.
    pub dragons_battlecry_extra: u8,
    /// Kaboom Bot Portrait: your Kaboom Bots' Deathrattles deal +N extra damage.
    pub kaboom_bot_bonus: u16,
    /// Impulsive Portrait: Impulsive Tricksters' Deathrattles target adjacent minions.
    pub impulsive_adjacent: bool,
    /// Bristlebach Portrait: Bristlebachs play Blood Gems on all friendly minions.
    pub bristlebach_portrait: bool,
    /// Macaw Portrait: Monstrous Macaws also trigger your left-most Battlecry.
    pub macaw_portrait: bool,
    /// Fang Anklet: number of Fang Anklets improving Beast bonus on each Beast summon.
    pub fang_anklet_stacks: u8,
    /// Ancient Wishbone: Hero Power triggers extra times.
    pub hero_power_extra_triggers: u8,
    /// Temporal Tampering: Tavern spells cast extra times.
    pub tavern_spell_extra_casts: u8,
    /// Czarina Portrait: Charging Czarinas also give Health.
    pub czarina_gives_health: bool,
    /// Mindslasher Portrait: Vicious Mindslashers also buff adjacent minions.
    pub mindslasher_adjacent: bool,
    /// Comfy Coffin: whenever you cast a Tavern spell, Undead gain +N Attack this game.
    pub comfy_coffin_undead_attack: u16,
    /// Miniature Ship: after you cast a Tavern spell, Pirates gain +atk/+hp.
    pub miniature_ship_bonus: (u16, u16),
    /// Wizard's Pipe: whenever you cast a Tavern spell, typeless minions gain +atk/+hp.
    pub wizards_pipe_bonus: (u16, u16),
    /// Corrupted Baton: after you cast a Tavern spell, your Deity gains +atk/+hp.
    pub corrupted_baton_bonus: (u16, u16),
    /// Bluegill Flippers: whenever you cast a Tavern spell, left-most minion in hand and board gain +atk/+hp.
    pub bluegill_flippers_bonus: (u16, u16),
    /// Flighty Portrait: after you cast a Tavern spell, Flighty Scouts in hand and board gain +atk/+hp.
    pub flighty_portrait_bonus: (u16, u16),
    /// Lorewalker Scroll: whenever you cast a spell on a friendly minion, give it +atk/+hp.
    pub lorewalker_scroll_bonus: (u16, u16),
    /// Lovely Locket: after casting a spell on a friendly minion, cast it on another friendly minion.
    pub lovely_locket: bool,
    /// Tide Raiser Portrait: remaining charges to add a copy of a combat spell to hand.
    pub tide_raiser_portrait_charges: u8,
    /// The Eye of Dalaran: whenever a friendly typeless minion dies, add a card to hand.
    pub eye_of_dalaran: bool,
    /// Divine Signet: remaining charges to add a card to hand after losing Divine Shield.
    pub divine_signet_charges: u8,
    /// Funeral Wreath: remaining charges to add a plain copy of a Reborn minion to hand.
    pub funeral_wreath_charges: u8,
    /// Eleventh Hour / Ice Block / Safety Patch: hero prevents lethal damage this combat.
    pub prevents_lethal: bool,
    /// Incubation Mutation: typeless minions have all minion types.
    pub all_tribes_for_typeless: bool,
    /// Colorful Camaraderie: Buddies have all minion types.
    pub all_tribes_for_buddies: bool,
    /// Bronzebeard Portrait: Brann Bronzebeards are Murlocs and Dragons.
    pub bronzebeard_portrait: bool,
    /// Active Combat Secrets.
    pub secrets: [Option<CombatSecret>; 5],
    pub secrets_len: u8,
    /// Player already holds an unplayable Lockbox (`BG36_520t`) in hand; subsequent Lockbox
    /// triggers shorten its timer instead of adding a new card to hand.
    #[serde(default)]
    pub has_lockbox: bool,
    /// Set when any fixed-capacity side effect array drops an excess item.
    #[serde(default)]
    pub overflowed: bool,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SideAvenge {
    pub deaths: NonZeroU8,
    pub effect: SideAvengeEffect,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum SideAvengeEffect {
    SummonAttackingWhelp {
        attack: u16,
        health: u16,
        step_attack: u16,
        step_health: u16,
    },
    DamageHighestHealthEnemy {
        damage: u16,
    },
    SummonAmalgam5050,
    TriggerFriendlyBattlecry,
    SummonTauntBeetles {
        count: NonZeroU8,
    },
    BuffWarband {
        attack: u16,
        health: u16,
    },
    ShareRightmostAttackToDragon,
    BuffWarbandAndDamage {
        attack: u16,
        health: u16,
        damage: u16,
    },
    ImproveBloodGems {
        attack: u16,
        health: u16,
    },
    GiveRandomUndeadReborn,
    ImproveTavernSpells {
        attack: u16,
        health: u16,
    },
    GainRandomMagnetic,
}

impl CombatEffects {
    pub fn push_start_effect(&mut self, effect: SideStartEffect) {
        self.push_start_effect_in_phase(effect.phase(), effect);
    }

    pub fn push_start_effect_in_phase(&mut self, phase: StartPhase, effect: SideStartEffect) {
        let idx = usize::from(self.start_effects_len);
        if idx < MAX_SIDE_START_EFFECTS {
            self.start_effects[idx] = Some(effect);
            self.start_effect_phases[idx] = Some(phase);
            self.start_effects_len += 1;
        } else {
            self.overflowed = true;
        }
    }

    pub fn start_phase_at(&self, idx: usize) -> StartPhase {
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

    pub fn push_side_avenge(&mut self, avenge: SideAvenge) {
        let idx = usize::from(self.side_avenge_len);
        if idx < self.side_avenges.len() {
            self.side_avenges[idx] = Some(avenge);
            self.side_avenge_len += 1;
        } else {
            self.overflowed = true;
        }
    }

    pub fn push_secret(&mut self, secret: CombatSecret) {
        let idx = usize::from(self.secrets_len);
        if idx < self.secrets.len() {
            self.secrets[idx] = Some(secret);
            self.secrets_len += 1;
        } else {
            self.overflowed = true;
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FragrantPhylactery {
    LowestAttack,
    EnchantedSlot {
        /// One-based index in the supplied warband.
        slot: NonZeroU8,
        #[serde(default)]
        damage_taken: i32,
    },
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Warband {
    pub tavern_tier: u8,
    pub hero_health: u16,
    pub minions: Vec<Minion>,
    #[serde(default)]
    pub hand: Vec<Minion>,
    #[serde(default)]
    pub teammate_minions: Vec<Minion>,
    #[serde(default)]
    pub soul_fermenter_minions: Vec<Minion>,
    #[serde(default)]
    pub pre_dead_aberrations: Vec<Minion>,
    #[serde(default)]
    pub blood_gem: BloodGem,
    #[serde(default)]
    pub undead_attack_bonus: u32,
    #[serde(default)]
    pub beetle_bonus: (u32, u32),
    #[serde(default)]
    pub tasty_lobster_level: u32,
    #[serde(default)]
    pub deathrattles_triggered: u32,
    #[serde(default)]
    pub automaton_count: u32,
    #[serde(default)]
    pub spells_cast_this_game: u32,
    #[serde(default)]
    pub tavern_spells_cast_this_game: u32,
    #[serde(default)]
    pub discarded_this_game: u32,
    #[serde(default)]
    pub whelps_summoned: u32,
    #[serde(default)]
    pub sanlayn_scribe_deaths: u32,
    #[serde(default)]
    pub elementals_played: u32,
    #[serde(default)]
    pub tavern_spell_bonus: (u16, u16),
    #[serde(default)]
    pub volumizer_bonus: (i32, i32),
    #[serde(default)]
    pub eternal_knight_bonus: (i32, i32),
    #[serde(default)]
    pub beast_aura: (i32, i32),
    #[serde(default)]
    pub whelp_bonus: (i32, i32),
    #[serde(default)]
    pub saved_units: Vec<Minion>,
    #[serde(default)]
    pub space_queue: Vec<SpaceSummon>,
    #[serde(default)]
    pub deity: Option<Deity>,
    #[serde(default)]
    pub effects: CombatEffects,
    /// Local change: how many minions from the left already had their turn to attack.
    #[serde(default)]
    pub attacked: u8,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scenario {
    pub friendly: Warband,
    pub opponent: Warband,
    pub damage_cap: Option<u8>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DuoWarband {
    pub tavern_tier: u8,
    pub minions: Vec<Minion>,
    #[serde(default)]
    pub blood_gem: BloodGem,
    #[serde(default)]
    pub undead_attack_bonus: u32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DuoTeam {
    /// Shared remaining Health plus Armor.
    pub effective_health: u16,
    /// The starting warband followed by its partner's reserve warband.
    pub warbands: [DuoWarband; 2],
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DuoScenario {
    pub friendly: DuoTeam,
    pub opponent: DuoTeam,
    pub damage_cap: Option<u8>,
}

#[derive(Clone, Copy, Debug)]
pub struct Settings {
    pub iterations: u32,
    pub seed: u64,
    pub time_budget: Option<Duration>,
    /// Optional target sampling margin in percentage points for each reported probability.
    pub precision: Option<f64>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            iterations: 10_000,
            seed: 1,
            time_budget: None,
            precision: None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoinflipStats {
    pub wins: u32,
    pub ties: u32,
    pub losses: u32,
}

impl CoinflipStats {
    pub fn total(self) -> u32 {
        self.wins + self.ties + self.losses
    }

    pub fn win_pct(self) -> Option<f32> {
        let t = self.total();
        (t > 0).then(|| self.wins as f32 * 100.0 / t as f32)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplayUnit {
    pub origin_slot: Option<usize>,
    pub name: String,
    pub attack: i32,
    pub health: i32,
    pub tier: u8,
    pub golden: bool,
    pub keywords: Vec<Keyword>,
    pub is_summon: bool,
    #[serde(default)]
    pub shield_hits: u8,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplayStep {
    pub step_index: usize,
    pub label: String,
    pub friendly: Vec<ReplayUnit>,
    pub opponent: Vec<ReplayUnit>,
    pub active_attacker: Option<(u8, usize)>,
    pub active_defender: Option<(u8, usize)>,
    pub friendly_hp: u16,
    pub opponent_hp: u16,
    pub final_damage: Option<i16>,
}

#[derive(Debug, Serialize)]
pub struct Simulation {
    pub completed: u32,
    pub indeterminate: u32,
    pub wins: u32,
    pub ties: u32,
    pub losses: u32,
    pub lethal: u32,
    pub death: u32,
    pub exact: bool,
    pub budget_reached: bool,
    pub converged: bool,
    pub win_margin_95_percentage_points: Option<f64>,
    pub elapsed_ms: f64,
    #[serde(default)]
    pub worst_loss_trial: Option<u32>,
    #[serde(default)]
    pub worst_loss_damage: Option<i16>,
    #[serde(default)]
    pub best_win_trial: Option<u32>,
    #[serde(default)]
    pub best_win_damage: Option<i16>,
    #[serde(default)]
    pub first_attacker: CoinflipStats,
    #[serde(default)]
    pub second_attacker: CoinflipStats,
    #[serde(default)]
    pub friendly_deity_awakened: u32,
    #[serde(default)]
    pub opponent_deity_awakened: u32,
    pub damage: DamageSummary,
}

impl Simulation {
    /// Number of trials that resolved to a win, tie, or loss.
    pub fn resolved_trials(&self) -> u32 {
        self.completed
    }

    /// Percentage of resolved trials represented by `count`, or `0.0` if none resolved.
    pub fn resolved_pct(&self, count: u32) -> f32 {
        if self.completed == 0 {
            0.0
        } else {
            (count as f32 / self.completed as f32) * 100.0
        }
    }

    /// Percentage of all attempted trials (`completed + indeterminate`) that were unresolved.
    pub fn unresolved_pct(&self) -> f32 {
        let total = self.completed.saturating_add(self.indeterminate);
        if total == 0 {
            0.0
        } else {
            (self.indeterminate as f32 / total as f32) * 100.0
        }
    }
}

#[derive(Debug, Serialize)]
pub struct DamageSummary {
    pub mean: Option<f64>,
    pub minimum: Option<i16>,
    pub maximum: Option<i16>,
    pub p10: Option<i16>,
    pub p90: Option<i16>,
    pub distribution: Vec<DamageBin>,
}

#[derive(Debug, Serialize)]
pub struct DamageBin {
    pub damage: i16,
    pub trials: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StateSizes {
    pub fight_state: usize,
    pub board: usize,
    pub unit: usize,
    pub minion: usize,
}

pub fn state_sizes() -> StateSizes {
    StateSizes {
        fight_state: std::mem::size_of::<fight::FightState>(),
        board: std::mem::size_of::<fight::Board>(),
        unit: std::mem::size_of::<fight::Unit>(),
        minion: std::mem::size_of::<Minion>(),
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PermEval {
    pub completed: u32,
    pub wins: u32,
    pub ties: u32,
    pub losses: u32,
    pub death: u32,
    pub damage_taken_sum: u64,
    pub exact: bool,
}

impl PermEval {
    pub fn win_pct(&self) -> f32 {
        self.wins as f32 * 100.0 / self.completed.max(1) as f32
    }

    pub fn death_pct(&self) -> f32 {
        self.death as f32 * 100.0 / self.completed.max(1) as f32
    }

    pub fn avg_dmg_taken(&self) -> f32 {
        self.damage_taken_sum as f32 / self.completed.max(1) as f32
    }
}

pub struct CompiledScenario {
    combat: fight::Combat,
    health: [u16; 2],
    prevents_lethal: [bool; 2],
}

pub fn compile_scenario_with_mode(
    scenario: &Scenario,
    start_mode: StartMode,
) -> Result<CompiledScenario> {
    let combat = fight::Combat::from_scenario_with_mode(scenario, start_mode)?;
    Ok(CompiledScenario {
        combat,
        health: [scenario.friendly.hero_health, scenario.opponent.hero_health],
        prevents_lethal: [
            scenario.friendly.effects.prevents_lethal,
            scenario.opponent.effects.prevents_lethal,
        ],
    })
}

pub fn compile_scenario(scenario: &Scenario) -> Result<CompiledScenario> {
    compile_scenario_with_mode(scenario, StartMode::PreCombat)
}

pub fn eval_scenarios_par(
    scenarios: &[(Scenario, StartMode)],
    iterations: u32,
    seed: u64,
) -> Vec<PermEval> {
    scenarios
        .par_iter()
        .map(
            |(scenario, start_mode)| match compile_scenario_with_mode(scenario, *start_mode) {
                Ok(compiled) => {
                    let order: Vec<usize> = (0..scenario.friendly.minions.len()).collect();
                    compiled.eval_friendly_permutation(&order, iterations, seed)
                }
                Err(_) => PermEval::default(),
            },
        )
        .collect()
}

#[cfg(windows)]
fn set_current_thread_below_normal() {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentThread() -> isize;
        fn SetThreadPriority(thread: isize, priority: i32) -> i32;
    }
    const THREAD_PRIORITY_BELOW_NORMAL: i32 = -1;
    // SAFETY: `GetCurrentThread` returns a pseudo-handle to the calling thread and
    // `SetThreadPriority` adjusts only this worker thread's scheduling priority.
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
    }
}

// Local change: Macs have priorities too.
#[cfg(target_os = "macos")]
fn set_current_thread_below_normal() {
    unsafe extern "C" {
        fn pthread_set_qos_class_self_np(class: u32, relative_priority: i32) -> i32;
    }
    const QOS_CLASS_UTILITY: u32 = 0x11;
    // SAFETY: adjusts only this worker thread's scheduling priority.
    unsafe {
        let _ = pthread_set_qos_class_self_np(QOS_CLASS_UTILITY, 0);
    }
}

fn low_priority_pool() -> &'static rayon::ThreadPool {
    static POOL: std::sync::OnceLock<rayon::ThreadPool> = std::sync::OnceLock::new();
    POOL.get_or_init(|| {
        let mut builder = rayon::ThreadPoolBuilder::new().num_threads(2);
        #[cfg(any(windows, target_os = "macos"))]
        {
            builder = builder.start_handler(|_| set_current_thread_below_normal());
        }
        builder
            .build()
            .expect("failed to build low-priority rayon pool")
    })
}

/// Returns the bounded thread count used for live combat odds (`clamp(logical_cores / 2 - 1, 1, 4)`).
pub fn live_pool_thread_count(logical_cores: usize) -> usize {
    (logical_cores / 2).saturating_sub(1).clamp(1, 4)
}

fn live_priority_pool() -> &'static rayon::ThreadPool {
    static POOL: std::sync::OnceLock<rayon::ThreadPool> = std::sync::OnceLock::new();
    POOL.get_or_init(|| {
        let logical = std::thread::available_parallelism()
            .map(usize::from)
            .unwrap_or(4);
        let mut builder =
            rayon::ThreadPoolBuilder::new().num_threads(live_pool_thread_count(logical));
        #[cfg(any(windows, target_os = "macos"))]
        {
            builder = builder.start_handler(|_| set_current_thread_below_normal());
        }
        builder
            .build()
            .expect("failed to build live-priority rayon pool")
    })
}

/// Runs live-match simulation work inside the bounded below-normal pool so Hearthstone combat
/// frame pacing is not starved across all logical cores.
pub fn run_in_live_pool<R: Send>(f: impl FnOnce() -> R + Send) -> R {
    live_priority_pool().install(f)
}

/// Evaluates `scenarios` in the bounded 2-thread below-normal-priority pool, cancelling cleanly
/// and returning `None` if `cancel_gen` diverges from `expected_gen`.
pub fn eval_scenarios_low_priority_cancellable(
    scenarios: &[(Scenario, StartMode)],
    iterations: u32,
    seed: u64,
    cancel_gen: &std::sync::atomic::AtomicU64,
    expected_gen: u64,
) -> Option<Vec<PermEval>> {
    use std::sync::atomic::Ordering;
    if cancel_gen.load(Ordering::Acquire) != expected_gen {
        return None;
    }
    let out: Option<Vec<PermEval>> = low_priority_pool().install(|| {
        scenarios
            .par_iter()
            .map(|(scenario, start_mode)| {
                if cancel_gen.load(Ordering::Acquire) != expected_gen {
                    return None;
                }
                let eval = match compile_scenario_with_mode(scenario, *start_mode) {
                    Ok(compiled) => {
                        let order: Vec<usize> = (0..scenario.friendly.minions.len()).collect();
                        compiled.eval_friendly_permutation(&order, iterations, seed)
                    }
                    Err(_) => PermEval::default(),
                };
                Some(eval)
            })
            .collect()
    });
    if cancel_gen.load(Ordering::Acquire) != expected_gen {
        return None;
    }
    out
}

impl CompiledScenario {
    fn eval_friendly_permutation_impl(
        &self,
        order: &[usize],
        iterations: u32,
        seed: u64,
        yield_flag: Option<&std::sync::atomic::AtomicBool>,
    ) -> Option<PermEval> {
        if iterations == 0 {
            return Some(PermEval::default());
        }
        if yield_flag.is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Acquire)) {
            return None;
        }
        let initial = self.combat.reordered_friendly_state(order);
        let run_one = |r: &mut TrialRandom| self.combat.run_state(&initial, r, None);
        let (first, drew) = trial(&run_one, seed, 0);
        let mut wins = 0_u32;
        let mut ties = 0_u32;
        let mut losses = 0_u32;
        let mut death = 0_u32;
        let mut damage_taken_sum = 0_u64;
        record_outcome_counts(
            first,
            self.health,
            self.prevents_lethal,
            &mut wins,
            &mut ties,
            &mut losses,
            &mut death,
            &mut damage_taken_sum,
        );
        if !drew && first.is_some() {
            return Some(PermEval {
                completed: wins + ties + losses,
                wins,
                ties,
                losses,
                death,
                damage_taken_sum,
                exact: true,
            });
        }
        for index in 1..iterations {
            if (index & 15) == 0
                && yield_flag.is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Acquire))
            {
                return None;
            }
            let (dmg, _) = trial(&run_one, seed, index);
            record_outcome_counts(
                dmg,
                self.health,
                self.prevents_lethal,
                &mut wins,
                &mut ties,
                &mut losses,
                &mut death,
                &mut damage_taken_sum,
            );
        }
        Some(PermEval {
            completed: wins + ties + losses,
            wins,
            ties,
            losses,
            death,
            damage_taken_sum,
            exact: false,
        })
    }

    pub fn eval_friendly_permutation(
        &self,
        order: &[usize],
        iterations: u32,
        seed: u64,
    ) -> PermEval {
        self.eval_friendly_permutation_impl(order, iterations, seed, None)
            .unwrap_or_default()
    }

    pub fn eval_friendly_permutations_low_priority(
        &self,
        orders: &[Vec<usize>],
        iterations: u32,
        seed: u64,
        yield_flag: &std::sync::atomic::AtomicBool,
    ) -> Option<Vec<PermEval>> {
        if yield_flag.load(std::sync::atomic::Ordering::Acquire) {
            return None;
        }
        low_priority_pool().install(|| {
            orders
                .par_iter()
                .map(|order| {
                    self.eval_friendly_permutation_impl(order, iterations, seed, Some(yield_flag))
                })
                .collect()
        })
    }

    pub fn eval_friendly_permutations_par(
        &self,
        orders: &[Vec<usize>],
        iterations: u32,
        seed: u64,
    ) -> Vec<PermEval> {
        if orders.len() < 8 && iterations >= 2000 {
            return orders
                .iter()
                .map(|order| self.eval_friendly_permutation_par(order, iterations, seed))
                .collect();
        }
        orders
            .par_iter()
            .map(|order| self.eval_friendly_permutation(order, iterations, seed))
            .collect()
    }

    fn eval_friendly_permutation_par(
        &self,
        order: &[usize],
        iterations: u32,
        seed: u64,
    ) -> PermEval {
        if iterations == 0 {
            return PermEval::default();
        }
        let initial = self.combat.reordered_friendly_state(order);
        let run_one = |r: &mut TrialRandom| self.combat.run_state(&initial, r, None);
        let (first, drew) = trial(&run_one, seed, 0);
        let mut wins = 0_u32;
        let mut ties = 0_u32;
        let mut losses = 0_u32;
        let mut death = 0_u32;
        let mut damage_taken_sum = 0_u64;
        record_outcome_counts(
            first,
            self.health,
            self.prevents_lethal,
            &mut wins,
            &mut ties,
            &mut losses,
            &mut death,
            &mut damage_taken_sum,
        );
        if !drew && first.is_some() {
            return PermEval {
                completed: wins + ties + losses,
                wins,
                ties,
                losses,
                death,
                damage_taken_sum,
                exact: true,
            };
        }
        const CHUNK: u32 = 250;
        let chunks = iterations.saturating_sub(1).div_ceil(CHUNK);
        let (pw, pt, pl, pd, pdmg) = (0..chunks)
            .into_par_iter()
            .map(|chunk| {
                let mut w = 0_u32;
                let mut t = 0_u32;
                let mut l = 0_u32;
                let mut d = 0_u32;
                let mut dmg_sum = 0_u64;
                let begin = 1 + chunk * CHUNK;
                let end = iterations.min(begin + CHUNK);
                for index in begin..end {
                    let (dmg, _) = trial(&run_one, seed, index);
                    record_outcome_counts(
                        dmg,
                        self.health,
                        self.prevents_lethal,
                        &mut w,
                        &mut t,
                        &mut l,
                        &mut d,
                        &mut dmg_sum,
                    );
                }
                (w, t, l, d, dmg_sum)
            })
            .reduce(
                || (0, 0, 0, 0, 0),
                |a, b| (a.0 + b.0, a.1 + b.1, a.2 + b.2, a.3 + b.3, a.4 + b.4),
            );
        wins += pw;
        ties += pt;
        losses += pl;
        death += pd;
        damage_taken_sum += pdmg;
        PermEval {
            completed: wins + ties + losses,
            wins,
            ties,
            losses,
            death,
            damage_taken_sum,
            exact: false,
        }
    }
}

#[allow(clippy::too_many_arguments)]
#[inline(always)]
fn record_outcome_counts(
    damage: Option<i16>,
    [friendly_health, _opponent_health]: [u16; 2],
    [friendly_prevents_lethal, _opponent_prevents_lethal]: [bool; 2],
    wins: &mut u32,
    ties: &mut u32,
    losses: &mut u32,
    death: &mut u32,
    damage_taken_sum: &mut u64,
) {
    let Some(damage) = damage else {
        return;
    };
    match damage.cmp(&0) {
        std::cmp::Ordering::Greater => *wins += 1,
        std::cmp::Ordering::Equal => *ties += 1,
        std::cmp::Ordering::Less => {
            *losses += 1;
            let taken = damage.unsigned_abs();
            *damage_taken_sum += u64::from(taken);
            if !friendly_prevents_lethal && taken >= friendly_health {
                *death += 1;
            }
        }
    }
}

pub fn simulate(scenario: &Scenario, settings: Settings) -> Result<Simulation> {
    simulate_solo(scenario, settings, None, StartMode::PreCombat)
}

pub fn simulate_with_mode(
    scenario: &Scenario,
    settings: Settings,
    start_mode: StartMode,
) -> Result<Simulation> {
    simulate_solo(scenario, settings, None, start_mode)
}

pub fn replay_combat_log(
    scenario: &Scenario,
    seed: u64,
    trial_index: u32,
    start_mode: StartMode,
    friendly_names: &[String],
    opponent_names: &[String],
) -> Result<Vec<String>> {
    let initial = fight::Combat::from_scenario_with_mode(scenario, start_mode)?;
    let mut random =
        TrialRandom::seeded(seed ^ u64::from(trial_index).wrapping_mul(0x9e37_79b9_7f4a_7c15));
    let prevents_lethal = [
        scenario.friendly.effects.prevents_lethal,
        scenario.opponent.effects.prevents_lethal,
    ];
    let health = [scenario.friendly.hero_health, scenario.opponent.hero_health];
    Ok(initial.run_traced(
        &mut random,
        None,
        health,
        prevents_lethal,
        [friendly_names, opponent_names],
    ))
}

pub fn replay_combat_steps(
    scenario: &Scenario,
    seed: u64,
    trial_index: u32,
    start_mode: StartMode,
    friendly_names: &[String],
    opponent_names: &[String],
) -> Result<Vec<ReplayStep>> {
    let initial = fight::Combat::from_scenario_with_mode(scenario, start_mode)?;
    let mut random =
        TrialRandom::seeded(seed ^ u64::from(trial_index).wrapping_mul(0x9e37_79b9_7f4a_7c15));
    let prevents_lethal = [
        scenario.friendly.effects.prevents_lethal,
        scenario.opponent.effects.prevents_lethal,
    ];
    let health = [scenario.friendly.hero_health, scenario.opponent.hero_health];
    Ok(initial.run_traced_steps(
        &mut random,
        None,
        health,
        prevents_lethal,
        [friendly_names, opponent_names],
    ))
}

fn simulate_solo(
    scenario: &Scenario,
    settings: Settings,
    first_attacker: Option<usize>,
    start_mode: StartMode,
) -> Result<Simulation> {
    let initial = fight::Combat::from_scenario_with_mode(scenario, start_mode)?;
    let prevents_lethal = [
        scenario.friendly.effects.prevents_lethal,
        scenario.opponent.effects.prevents_lethal,
    ];
    run_trials(
        scenario.friendly.hero_health,
        scenario.opponent.hero_health,
        prevents_lethal,
        settings,
        |random| {
            let (dmg, friendly_first, deity_awakened) =
                initial.run_detailed(random, first_attacker);
            (dmg, Some(friendly_first), deity_awakened)
        },
    )
}

pub fn simulate_duos(scenario: &DuoScenario, settings: Settings) -> Result<Simulation> {
    let initial = fight::DuoCombat::from_scenario(scenario)?;
    run_trials(
        scenario.friendly.effective_health,
        scenario.opponent.effective_health,
        [false, false],
        settings,
        |random| (initial.run(random), None, [false, false]),
    )
}

fn run_trials(
    friendly_health: u16,
    opponent_health: u16,
    prevents_lethal: [bool; 2],
    settings: Settings,
    fight: impl Fn(&mut TrialRandom) -> (Option<i16>, Option<bool>, [bool; 2]) + Sync,
) -> Result<Simulation> {
    ensure!(
        (1..=1_000_000).contains(&settings.iterations),
        "Iterations must be between 1 and 1,000,000"
    );
    ensure!(
        settings
            .precision
            .is_none_or(|value| value > 0.0 && value <= 50.0),
        "Precision must be greater than zero and at most 50 percentage points"
    );
    let health = [friendly_health, opponent_health];
    let start = Instant::now();
    let ((first, first_attacker_flag, first_deity_awakened), random) =
        trial(&fight, settings.seed, 0);
    let exact = !random && first.is_some();
    let mut totals = Totals::default();
    totals.record(
        first,
        first_attacker_flag,
        first_deity_awakened,
        health,
        prevents_lethal,
        0,
    );
    let mut converged = false;
    if !exact && settings.time_budget.is_none_or(|cap| start.elapsed() < cap) {
        let batch_size = if settings.precision.is_some() {
            BATCH
        } else {
            1000
        };
        let has_budget = settings.time_budget.is_some();
        let batches = settings.iterations.saturating_sub(1).div_ceil(batch_size);
        let mut begin_batch = 0;
        let mut end_batch = if settings.precision.is_some() {
            FIRST_PRECISION_CHECK_BATCHES.min(batches)
        } else {
            batches
        };
        while begin_batch < end_batch {
            let next = (begin_batch..end_batch)
                .into_par_iter()
                .map(|batch| {
                    let mut totals = Totals::default();
                    let begin = 1 + batch * batch_size;
                    for index in begin..settings.iterations.min(begin + batch_size) {
                        if has_budget
                            && ((index - begin) & 15) == 0
                            && settings
                                .time_budget
                                .is_some_and(|cap| start.elapsed() >= cap)
                        {
                            break;
                        }
                        let ((signed_damage, friendly_first, deity_awakened), _) =
                            trial(&fight, settings.seed, index);
                        totals.record(
                            signed_damage,
                            friendly_first,
                            deity_awakened,
                            health,
                            prevents_lethal,
                            index,
                        );
                    }
                    totals
                })
                .reduce(Totals::default, Totals::merge);
            totals = totals.merge(next);
            let completed = totals.wins + totals.ties + totals.losses;
            let expected = (1 + end_batch * batch_size).min(settings.iterations);
            if completed + totals.indeterminate < expected || end_batch == batches {
                break;
            }
            if let Some(precision) = settings.precision
                && totals.indeterminate == 0
                && [
                    totals.wins,
                    totals.ties,
                    totals.losses,
                    totals.lethal,
                    totals.death,
                ]
                .into_iter()
                .all(|count| sampling_margin(count, completed) <= precision)
            {
                converged = true;
                break;
            }
            begin_batch = end_batch;
            end_batch = (end_batch * 2).min(batches);
        }
    }
    let completed = totals.wins + totals.ties + totals.losses;
    let margin = if exact {
        Some(0.0)
    } else if completed > 0 {
        Some(sampling_margin(totals.wins, completed))
    } else {
        None
    };
    Ok(Simulation {
        completed,
        indeterminate: totals.indeterminate,
        wins: totals.wins,
        ties: totals.ties,
        losses: totals.losses,
        lethal: totals.lethal,
        death: totals.death,
        exact,
        budget_reached: !exact
            && !converged
            && completed + totals.indeterminate < settings.iterations,
        converged,
        win_margin_95_percentage_points: margin,
        elapsed_ms: start.elapsed().as_secs_f64() * 1000.0,
        worst_loss_trial: totals.worst_loss_trial,
        worst_loss_damage: totals.worst_loss_trial.map(|_| totals.worst_loss_damage),
        best_win_trial: totals.best_win_trial,
        best_win_damage: totals.best_win_trial.map(|_| totals.best_win_damage),
        first_attacker: totals.first_attacker,
        second_attacker: totals.second_attacker,
        friendly_deity_awakened: totals.friendly_deity_awakened,
        opponent_deity_awakened: totals.opponent_deity_awakened,
        damage: totals.summary(completed),
    })
}

fn sampling_margin(count: u32, completed: u32) -> f64 {
    let n = f64::from(completed);
    let p = f64::from(count) / n;
    let z = 1.959_963_984_540_054;
    100.0 * z * (p * (1.0 - p) / n + z * z / (4.0 * n * n)).sqrt() / (1.0 + z * z / n)
}

#[inline(always)]
fn trial<R>(fight: &impl Fn(&mut TrialRandom) -> R, seed: u64, index: u32) -> (R, bool) {
    let mut random =
        TrialRandom::seeded(seed ^ u64::from(index).wrapping_mul(0x9e37_79b9_7f4a_7c15));
    (fight(&mut random), random.drew)
}

#[derive(Clone, Copy)]
struct TrialRandom {
    state: u64,
    drew: bool,
}

impl TrialRandom {
    #[inline(always)]
    fn seeded(seed: u64) -> Self {
        Self {
            state: seed,
            drew: false,
        }
    }

    #[inline(always)]
    fn next_u32(&mut self) -> u32 {
        self.state = self.state.wrapping_add(0xa076_1d64_78bd_642f);
        let t = u128::from(self.state).wrapping_mul(u128::from(self.state ^ 0xe703_7ed1_a0b4_28db));
        (((t >> 64) ^ t) >> 32) as u32
    }

    #[inline(always)]
    fn choose(&mut self, size: u8) -> u8 {
        self.choose_usize(usize::from(size)) as u8
    }

    #[inline(always)]
    fn choose_usize(&mut self, size: usize) -> usize {
        debug_assert!(size > 0);
        if size <= 1 {
            return 0;
        }
        self.drew = true;
        // Fast unbiased Lemire 32-bit range reduction.
        let s = size as u64;
        let mut x = u64::from(self.next_u32());
        let mut m = x * s;
        let mut l = m as u32;
        if u64::from(l) < s {
            let threshold = (0_u32.wrapping_sub(s as u32)) % (s as u32);
            while l < threshold {
                x = u64::from(self.next_u32());
                m = x * s;
                l = m as u32;
            }
        }
        (m >> 32) as usize
    }
}

struct Totals {
    damage: [u32; HISTOGRAM_SIZE],
    wins: u32,
    ties: u32,
    losses: u32,
    lethal: u32,
    death: u32,
    indeterminate: u32,
    worst_loss_damage: i16,
    worst_loss_trial: Option<u32>,
    best_win_damage: i16,
    best_win_trial: Option<u32>,
    first_attacker: CoinflipStats,
    second_attacker: CoinflipStats,
    friendly_deity_awakened: u32,
    opponent_deity_awakened: u32,
}

impl Default for Totals {
    fn default() -> Self {
        Self {
            damage: [0; HISTOGRAM_SIZE],
            wins: 0,
            ties: 0,
            losses: 0,
            lethal: 0,
            death: 0,
            indeterminate: 0,
            worst_loss_damage: 0,
            worst_loss_trial: None,
            best_win_damage: 0,
            best_win_trial: None,
            first_attacker: CoinflipStats::default(),
            second_attacker: CoinflipStats::default(),
            friendly_deity_awakened: 0,
            opponent_deity_awakened: 0,
        }
    }
}

impl Totals {
    fn record(
        &mut self,
        damage: Option<i16>,
        friendly_first: Option<bool>,
        [friendly_deity_awakened, opponent_deity_awakened]: [bool; 2],
        [friendly_health, opponent_health]: [u16; 2],
        [friendly_prevents_lethal, opponent_prevents_lethal]: [bool; 2],
        trial_index: u32,
    ) {
        let Some(damage) = damage else {
            self.indeterminate += 1;
            return;
        };
        self.friendly_deity_awakened += u32::from(friendly_deity_awakened);
        self.opponent_deity_awakened += u32::from(opponent_deity_awakened);
        self.damage[(damage + MAX_DAMAGE as i16) as usize] += 1;
        if damage > 0 {
            self.wins += 1;
            match friendly_first {
                Some(true) => self.first_attacker.wins += 1,
                Some(false) => self.second_attacker.wins += 1,
                None => {}
            }
            if !opponent_prevents_lethal {
                self.lethal += u32::from(damage as u16 >= opponent_health);
            }
            if self.best_win_trial.is_none()
                || damage > self.best_win_damage
                || (damage == self.best_win_damage
                    && self.best_win_trial.is_some_and(|best| trial_index < best))
            {
                self.best_win_damage = damage;
                self.best_win_trial = Some(trial_index);
            }
        } else if damage < 0 {
            self.losses += 1;
            match friendly_first {
                Some(true) => self.first_attacker.losses += 1,
                Some(false) => self.second_attacker.losses += 1,
                None => {}
            }
            if !friendly_prevents_lethal {
                self.death += u32::from(damage.unsigned_abs() >= friendly_health);
            }
            if self.worst_loss_trial.is_none()
                || damage < self.worst_loss_damage
                || (damage == self.worst_loss_damage
                    && self.worst_loss_trial.is_some_and(|best| trial_index < best))
            {
                self.worst_loss_damage = damage;
                self.worst_loss_trial = Some(trial_index);
            }
        } else {
            self.ties += 1;
            match friendly_first {
                Some(true) => self.first_attacker.ties += 1,
                Some(false) => self.second_attacker.ties += 1,
                None => {}
            }
        }
    }

    fn merge(mut self, rhs: Self) -> Self {
        for (bucket, next) in self.damage.iter_mut().zip(rhs.damage) {
            *bucket += next;
        }
        self.wins += rhs.wins;
        self.ties += rhs.ties;
        self.losses += rhs.losses;
        self.lethal += rhs.lethal;
        self.death += rhs.death;
        self.indeterminate += rhs.indeterminate;
        self.first_attacker.wins += rhs.first_attacker.wins;
        self.first_attacker.ties += rhs.first_attacker.ties;
        self.first_attacker.losses += rhs.first_attacker.losses;
        self.second_attacker.wins += rhs.second_attacker.wins;
        self.second_attacker.ties += rhs.second_attacker.ties;
        self.second_attacker.losses += rhs.second_attacker.losses;
        self.friendly_deity_awakened += rhs.friendly_deity_awakened;
        self.opponent_deity_awakened += rhs.opponent_deity_awakened;
        if let Some(rhs_trial) = rhs.worst_loss_trial {
            let take_rhs = match self.worst_loss_trial {
                None => true,
                Some(lhs_trial) => {
                    rhs.worst_loss_damage < self.worst_loss_damage
                        || (rhs.worst_loss_damage == self.worst_loss_damage
                            && rhs_trial < lhs_trial)
                }
            };
            if take_rhs {
                self.worst_loss_damage = rhs.worst_loss_damage;
                self.worst_loss_trial = Some(rhs_trial);
            }
        }
        if let Some(rhs_trial) = rhs.best_win_trial {
            let take_rhs = match self.best_win_trial {
                None => true,
                Some(lhs_trial) => {
                    rhs.best_win_damage > self.best_win_damage
                        || (rhs.best_win_damage == self.best_win_damage && rhs_trial < lhs_trial)
                }
            };
            if take_rhs {
                self.best_win_damage = rhs.best_win_damage;
                self.best_win_trial = Some(rhs_trial);
            }
        }
        self
    }

    fn summary(&self, completed: u32) -> DamageSummary {
        let distribution: Vec<_> = self
            .damage
            .iter()
            .enumerate()
            .filter(|&(_, &trials)| trials != 0)
            .map(|(index, &trials)| DamageBin {
                damage: index as i16 - MAX_DAMAGE as i16,
                trials,
            })
            .collect();
        let percentile = |percentage: u64| {
            let cutoff = (completed as u64 * percentage).div_ceil(100);
            let mut seen = 0;
            for bin in &distribution {
                seen += u64::from(bin.trials);
                if seen >= cutoff {
                    return Some(bin.damage);
                }
            }
            None
        };
        let total = distribution
            .iter()
            .map(|bin| i64::from(bin.damage) * i64::from(bin.trials))
            .sum::<i64>();
        DamageSummary {
            mean: (completed > 0).then(|| total as f64 / completed as f64),
            minimum: distribution.first().map(|bin| bin.damage),
            maximum: distribution.last().map(|bin| bin.damage),
            p10: percentile(10),
            p90: percentile(90),
            distribution,
        }
    }
}

#[cfg(test)]
mod precision_tests {
    use super::*;

    #[test]
    fn low_variance_results_stop_at_the_first_precision_check() {
        let settings = Settings {
            precision: Some(1.0),
            ..Settings::default()
        };
        let sim = run_trials(10, 10, [false, false], settings, |random| {
            (Some(i16::from(random.choose(2)) + 1), None, [false, false])
        })
        .unwrap();
        assert!(sim.converged);
        assert!(!sim.exact && !sim.budget_reached);
        assert_eq!(sim.completed, 1 + FIRST_PRECISION_CHECK_BATCHES * BATCH);
    }

    #[test]
    fn mixed_outcomes_require_more_samples_even_if_win_margin_is_small() {
        let settings = Settings {
            precision: Some(0.5),
            ..Settings::default()
        };
        let sim = run_trials(10, 10, [false, false], settings, |random| {
            (Some(-i16::from(random.choose(2))), None, [false, false])
        })
        .unwrap();
        assert!(!sim.converged && !sim.budget_reached);
        assert_eq!(sim.completed, settings.iterations);
        assert!(sim.win_margin_95_percentage_points.unwrap() < 0.5);
    }

    #[test]
    fn time_budget_and_precision_stop_have_distinct_results() {
        let settings = Settings {
            precision: Some(1.0),
            time_budget: Some(Duration::ZERO),
            ..Settings::default()
        };
        let sim = run_trials(10, 10, [false, false], settings, |random| {
            (Some(i16::from(random.choose(2))), None, [false, false])
        })
        .unwrap();
        assert_eq!(sim.completed, 1);
        assert!(sim.budget_reached && !sim.converged);
    }

    #[test]
    fn coinflip_split_sums_to_completed_trials() {
        // Equal-size 1-minion boards where winning vs losing depends on the opening coinflip.
        let scenario = Scenario {
            friendly: Warband {
                tavern_tier: 3,
                hero_health: 30,
                minions: vec![Minion {
                    attack: 3,
                    health: 2,
                    tier: 2,
                    keywords: vec![Keyword::ImmuneWhileAttacking],
                    ..Minion::default()
                }],
                ..Default::default()
            },
            opponent: Warband {
                tavern_tier: 3,
                hero_health: 30,
                minions: vec![Minion {
                    attack: 3,
                    health: 2,
                    tier: 2,
                    keywords: vec![Keyword::ImmuneWhileAttacking],
                    ..Minion::default()
                }],
                ..Default::default()
            },
            damage_cap: None,
        };
        let sim = simulate(
            &scenario,
            Settings {
                iterations: 200,
                seed: 7,
                time_budget: None,
                precision: None,
            },
        )
        .unwrap();
        assert_eq!(sim.completed, 200);
        assert_eq!(
            sim.first_attacker.total() + sim.second_attacker.total(),
            sim.completed
        );
        assert!(sim.first_attacker.total() > 0 && sim.second_attacker.total() > 0);
        assert_eq!(sim.first_attacker.wins, sim.first_attacker.total());
        assert_eq!(sim.second_attacker.losses, sim.second_attacker.total());
        assert!(sim.best_win_trial.is_some());
        assert!(sim.best_win_damage.is_some_and(|d| d > 0));
        assert!(sim.worst_loss_trial.is_some());
        assert!(sim.worst_loss_damage.is_some_and(|d| d < 0));
        assert_eq!(sim.first_attacker.win_pct(), Some(100.0));
        assert_eq!(sim.second_attacker.win_pct(), Some(0.0));
    }

    #[test]
    fn replay_combat_steps_is_deterministic_and_matches_trial_outcome() {
        let scenario = Scenario {
            friendly: Warband {
                tavern_tier: 3,
                hero_health: 30,
                minions: vec![
                    Minion {
                        attack: 4,
                        health: 5,
                        tier: 2,
                        ..Minion::default()
                    },
                    Minion {
                        attack: 2,
                        health: 2,
                        tier: 1,
                        ..Minion::default()
                    },
                ],
                ..Default::default()
            },
            opponent: Warband {
                tavern_tier: 3,
                hero_health: 30,
                minions: vec![Minion {
                    attack: 5,
                    health: 4,
                    tier: 2,
                    ..Minion::default()
                }],
                ..Default::default()
            },
            damage_cap: None,
        };
        let f_names = vec!["Alpha".to_string(), "Beta".to_string()];
        let o_names = vec!["Enemy".to_string()];
        let sim = simulate(
            &scenario,
            Settings {
                iterations: 40,
                seed: 99,
                time_budget: None,
                precision: None,
            },
        )
        .unwrap();
        let trial_idx = sim.best_win_trial.expect("expected win trial");
        let steps_a = replay_combat_steps(
            &scenario,
            99,
            trial_idx,
            StartMode::PreCombat,
            &f_names,
            &o_names,
        )
        .unwrap();
        let steps_b = replay_combat_steps(
            &scenario,
            99,
            trial_idx,
            StartMode::PreCombat,
            &f_names,
            &o_names,
        )
        .unwrap();
        assert_eq!(steps_a, steps_b);
        assert_eq!(steps_a[0].label, "Opening Boards");
        assert_eq!(steps_a[0].friendly[0].origin_slot, Some(0));
        assert_eq!(steps_a[0].friendly[1].origin_slot, Some(1));
        assert_eq!(steps_a[0].opponent[0].origin_slot, Some(0));
        assert_eq!(steps_a.last().unwrap().final_damage, sim.best_win_damage);
    }

    #[test]
    fn low_priority_perm_eval_respects_yield_flag() {
        let scenario = Scenario {
            friendly: Warband {
                tavern_tier: 2,
                hero_health: 5,
                minions: vec![
                    Minion {
                        attack: 1,
                        health: 2,
                        tier: 1,
                        ..Minion::default()
                    },
                    Minion {
                        attack: 2,
                        health: 2,
                        tier: 1,
                        ..Minion::default()
                    },
                ],
                ..Default::default()
            },
            opponent: Warband {
                tavern_tier: 4,
                hero_health: 30,
                minions: vec![Minion {
                    attack: 10,
                    health: 10,
                    tier: 3,
                    ..Minion::default()
                }],
                ..Default::default()
            },
            damage_cap: None,
        };
        let compiled = compile_scenario_with_mode(&scenario, StartMode::PreCombat).unwrap();
        let orders = vec![vec![0, 1], vec![1, 0]];
        let yield_true = std::sync::atomic::AtomicBool::new(true);
        assert!(
            compiled
                .eval_friendly_permutations_low_priority(&orders, 50, 1, &yield_true)
                .is_none()
        );
        let yield_false = std::sync::atomic::AtomicBool::new(false);
        let evals = compiled
            .eval_friendly_permutations_low_priority(&orders, 50, 1, &yield_false)
            .expect("should complete when yield flag is false");
        assert_eq!(evals.len(), 2);
        assert!(evals[0].completed >= 1);
        assert_eq!(evals[0].death, evals[0].completed);
        assert!(evals[0].damage_taken_sum > 0);
        assert!(evals[0].avg_dmg_taken() > 0.0);
        assert!(evals[0].death_pct() > 99.0);
    }

    #[test]
    fn live_pool_sizing_and_execution_respects_bounds() {
        for (cores, expected) in [
            (1, 1),
            (2, 1),
            (4, 1),
            (6, 2),
            (8, 3),
            (10, 4),
            (16, 4),
            (32, 4),
        ] {
            assert_eq!(live_pool_thread_count(cores), expected, "cores={cores}");
        }
        assert_eq!(run_in_live_pool(|| 42), 42);
    }

    #[test]
    fn eval_scenarios_low_priority_cancellable_respects_generation() {
        let scenario = Scenario {
            friendly: Warband {
                tavern_tier: 2,
                hero_health: 20,
                minions: vec![Minion {
                    attack: 3,
                    health: 3,
                    tier: 1,
                    ..Minion::default()
                }],
                ..Default::default()
            },
            opponent: Warband {
                tavern_tier: 2,
                hero_health: 20,
                minions: vec![Minion {
                    attack: 2,
                    health: 2,
                    tier: 1,
                    ..Minion::default()
                }],
                ..Default::default()
            },
            damage_cap: None,
        };
        let scenarios = vec![
            (scenario.clone(), StartMode::PreCombat),
            (scenario, StartMode::PreCombat),
        ];
        let cancel_gen = std::sync::atomic::AtomicU64::new(7);
        assert!(
            eval_scenarios_low_priority_cancellable(&scenarios, 20, 1, &cancel_gen, 6).is_none(),
            "mismatched expected_gen must cancel immediately"
        );
        let evals = eval_scenarios_low_priority_cancellable(&scenarios, 20, 1, &cancel_gen, 7)
            .expect("matching expected_gen should complete");
        assert_eq!(evals.len(), 2);
        assert!(evals.iter().all(|e| e.completed >= 1));
    }
}
