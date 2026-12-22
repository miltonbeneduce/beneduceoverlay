use crate::{
    CombatEffects, CombatSecret, CombatStatDoubler, Deathrattle, FriendlyDeathrattle, RallyEffect,
    SideStartEffect, StartOfCombatRule, StartPhase, Tribe,
};
use bg_state_engine::SideSnapshot;
use std::num::NonZeroU8;

pub(crate) const BOON_OF_BEETLES: &str = "BG28_603";
pub(crate) const DIREMUCK_ENCH: &str = "BG27_556pe";
pub(crate) const INVULNERABILITY: &str = "BG36_MidGameEffect_000t60e";
pub(crate) const BROOD_OF_NOZDORMU: &str = "BG34_889";
pub(crate) const UPPER_HAND: &str = "BG28_573";
pub(crate) const SHARING_IS_CARING: &str = "BG31_889";

pub(crate) fn is_implemented(card_id: &str) -> bool {
    matches!(
        card_id,
        // Eternal Knight death counter, San'layn Scribe death counter, Undead Attack bonus, Beetle counter, Blood Gem counter,
        // Fang Anklet Beast counter, Greater Eternal Portrait counter, and Rapid Reanimation marker.
        "BG25_008pe"
            | "BG_TTN_401pe"
            | "BG37_900e"
            | "BGDUO31_208pe"
            | "BG25_011pe"
            | "BG31_808pe"
            | "BG26_159pe"
            | "BG35_MagicItem_701pe"
            | "BG36_MagicItem_216pe"
            | "BG25_HERO_103pe"
            // Humming Bird combat Beast attack aura & Enchanted Sentinel magnetized Tavern spell aura.
            | "BG26_805pe"
            | "BG35_341e"
            | "BG35_341_Ge"
            // Secrets modelled in `CombatEffects`.
            | BOON_OF_BEETLES
            | "TB_Bacon_Secrets_01"
            | "TB_Bacon_Secrets_01b"
            | "TB_Bacon_Secrets_02"
            | "TB_Bacon_Secrets_04"
            | "TB_Bacon_Secrets_05"
            | "TB_Bacon_Secrets_07"
            | "TB_Bacon_Secrets_07b"
            | "TB_Bacon_Secrets_07e"
            | "TB_Bacon_Secrets_08"
            | "TB_Bacon_Secrets_10"
            | "TB_Bacon_Secrets_10b"
            | "TB_Bacon_Secrets_11"
            | "TB_Bacon_Secrets_12"
            | "BG27_Anomaly_575t"
            | "TB_Bacon_Secrets_14"
            | "TB_Bacon_Secrets_15"
            | "TB_Bacon_Secrets_15b"
            | "TB_Bacon_Secrets_15e"
            // Start-of-Combat shop-pool Tavern spells.
            | BROOD_OF_NOZDORMU
            | UPPER_HAND
            | SHARING_IS_CARING
            // Bru'kan Earth Invocation & Sneed's Replicate Deathrattle enchantments.
            | "BG22_HERO_001p_t1e"
            | "BG21_HERO_030pe"
            | "BG_OldGod"
            // Granted Deathrattle enchantments (Auto Assembler, Blood Gems, Flagbearing, Frosty Globe,
            // Spellcraft, Skyward).
            | "BG32_172e"
            | "BG32_172_Ge"
            | "BG30_119e"
            | "BG30_119_Ge"
            | "BG30_MagicItem_952e"
            | "BG30_MagicItem_411e"
            | "BG30_MagicItem_917e"
            | "BG35_MagicItem_740e2"
            // Season 36 Dark Gift / Mid-Game enchantments modelled per minion.
            | "BG36_MidGameEffect_000t15e"
            | INVULNERABILITY
            | "BG36_MidGameEffect_000te2"
            | "BG36_MidGameEffect_000t2e2"
            | "BG36_MidGameEffect_000t3e2"
            | "BG36_MidGameEffect_000t5e2"
            | "BG36_MidGameEffect_000t30e"
            | "BG36_MidGameEffect_000t30te"
            | "BG36_MidGameEffect_000t50e"
            | "BG36_MidGameEffect_000t61e"
            | "BG36_MidGameEffect_000t80e"
            | "BG36_MidGameEffect_000t29e"
            | "BG36_MidGameEffect_000t29te"
            // Season 36 Dark Gift / Anomaly Start-of-Combat enchantments.
            | "BG36_MidGameEffect_000t89e"
            | "BG36_MidGameEffect_000t16e"
            | "BG36_MidGameEffect_000t9e2"
            | "BG36_MidGameEffect_000t90e"
            | "BG36_MidGameEffect_000t71e"
            | "BG36_MidGameEffect_000t7e2"
            | "BG36_MidGameEffect_000t81e"
            // Devouring Hunger Recruit stat-consumption buff.
            | "DMF_004t5e"
    )
}

pub(crate) fn enchantment_deathrattle(card_id: &str) -> Option<Deathrattle> {
    if card_id == "BG37_900e" {
        return Some(Deathrattle {
            tribes: vec![Tribe::Undead],
            attack: 1,
            health: 1,
            tier: 1,
            count: 1,
            ..Deathrattle::default()
        });
    }
    if card_id == "BG22_HERO_001p_t1e" {
        return Some(Deathrattle {
            tribes: vec![Tribe::Elemental],
            attack: 1,
            health: 1,
            tier: 1,
            count: 1,
            ..Deathrattle::default()
        });
    }
    let effect = match card_id {
        "BG36_MidGameEffect_000te2" => FriendlyDeathrattle::GiveOwnAttackToRandomAlly,
        "BG36_MidGameEffect_000t2e2" => FriendlyDeathrattle::GiveOwnMaxHealthToRandomAlly,
        "BG36_MidGameEffect_000t61e" => FriendlyDeathrattle::SummonGolemWithOwnStats,
        "BG35_MagicItem_740e2" => FriendlyDeathrattle::BuffWarband {
            attack: 3,
            health: 3,
        },
        "BG32_172e" => FriendlyDeathrattle::SummonAutomaton {
            count: NonZeroU8::new(1).unwrap(),
            golden: false,
        },
        "BG32_172_Ge" => FriendlyDeathrattle::SummonAutomaton {
            count: NonZeroU8::new(1).unwrap(),
            golden: true,
        },
        "BG30_119e" => FriendlyDeathrattle::SummonScallywag { golden: false },
        "BG30_119_Ge" => FriendlyDeathrattle::SummonScallywag { golden: true },
        "BG30_MagicItem_952e" => FriendlyDeathrattle::FlourishingFrostling,
        // Non-combat Deathrattle enchantments (Blood Gems, Spellcraft, Refreshes, Tavern spells)
        // still fire DR hooks (Fish of N'Zoth, Unholy Sanctum, Titus, Phylactery, etc.).
        "BG36_MidGameEffect_000t5e2" => FriendlyDeathrattle::GainHandCards {
            count: NonZeroU8::new(1).unwrap(),
        },
        "BG21_HERO_030pe" => FriendlyDeathrattle::SummonLowerTier,
        "BG30_MagicItem_411e" | "BG30_MagicItem_917e" | "BG36_MidGameEffect_000t52e" => {
            FriendlyDeathrattle::NoOp
        }
        _ => return None,
    };
    Some(Deathrattle {
        count: 0,
        friendly_effect: Some(effect),
        ..Deathrattle::default()
    })
}

pub(crate) fn deathrattle_scaling(card_id: &str) -> Option<(u16, u16)> {
    Some(match card_id {
        "BG36_MidGameEffect_000t29te" => (1, 1),
        "BG36_MidGameEffect_000t29e" => (2, 2),
        _ => return None,
    })
}

pub(crate) fn combat_stat_doubler(card_id: &str) -> Option<CombatStatDoubler> {
    (card_id == "BG36_MidGameEffect_000t50e").then_some(CombatStatDoubler::SelfOnly)
}

pub(crate) fn tavern_spell_scaling(card_id: &str) -> Option<(u16, u16)> {
    Some(match card_id {
        "BG36_MidGameEffect_000t30e" => (3, 3),
        "BG36_MidGameEffect_000t30te" => (2, 2),
        _ => return None,
    })
}

pub(crate) fn enchantment_rally(card_id: &str) -> Option<RallyEffect> {
    Some(match card_id {
        "BG36_MidGameEffect_000t3e2" => RallyEffect::GainMostCommonTribe {
            count: NonZeroU8::new(1).unwrap(),
        },
        "BG36_MidGameEffect_000t80e" => RallyEffect::GainHandCards {
            count: NonZeroU8::new(2).unwrap(),
        },
        _ => return None,
    })
}

pub(crate) fn enchantment_start_of_combat_rule(card_id: &str) -> Option<StartOfCombatRule> {
    Some(match card_id {
        "BG36_MidGameEffect_000t89e" => StartOfCombatRule::GainDeityStats {
            multiplier: NonZeroU8::MIN,
        },
        "BG36_MidGameEffect_000t16e" => StartOfCombatRule::TriggerOwnDeathrattles,
        "BG36_MidGameEffect_000t9e2" => StartOfCombatRule::GainLeftNeighborAttack,
        "BG36_MidGameEffect_000t90e" => StartOfCombatRule::SummonExactCopy,
        "BG36_MidGameEffect_000t71e" => StartOfCombatRule::MultiplyOwnStats {
            attack_mult: NonZeroU8::new(2).unwrap(),
            health_mult: NonZeroU8::new(1).unwrap(),
        },
        "BG36_MidGameEffect_000t7e2" => StartOfCombatRule::MultiplyOwnStats {
            attack_mult: NonZeroU8::new(1).unwrap(),
            health_mult: NonZeroU8::new(2).unwrap(),
        },
        "BG36_MidGameEffect_000t81e" => StartOfCombatRule::MultiplyOwnStats {
            attack_mult: NonZeroU8::new(3).unwrap(),
            health_mult: NonZeroU8::new(3).unwrap(),
        },
        _ => return None,
    })
}

pub(crate) fn is_beetle(card_id: &str) -> bool {
    matches!(card_id, "BG28_603t" | "BG28_603t_G")
}

pub(crate) fn apply_combat_effects(side: &SideSnapshot, effects: &mut CombatEffects) {
    effects.boon_of_beetles = side
        .other
        .iter()
        .filter(|entity| {
            entity.card_id.as_deref() == Some(BOON_OF_BEETLES)
                && entity.zone.as_deref() == Some("SECRET")
        })
        .map(|entity| {
            let remaining = entity
                .tag_i64("TAG_SCRIPT_DATA_NUM_3")
                .or_else(|| entity.tag_i64("QUEST_PROGRESS_TOTAL"))
                .filter(|&v| v > 0)
                .map(|v| if v == 1 { 2 } else { v })
                .unwrap_or(2);
            u8::try_from(remaining.clamp(0, 7)).unwrap_or(2)
        })
        .fold(0_u8, u8::saturating_add);

    let player_enchs = side
        .player
        .as_ref()
        .into_iter()
        .flat_map(|player| player.enchantments.iter());
    for entity in side.other.iter().chain(player_enchs) {
        let Some(card_id) = entity.card_id.as_deref() else {
            continue;
        };
        if entity.zone.as_deref() == Some("SECRET") {
            match card_id {
                "TB_Bacon_Secrets_01" => {
                    effects.push_secret(CombatSecret::VenomstrikeTrap { reborn: false });
                }
                "TB_Bacon_Secrets_01b" => {
                    effects.push_secret(CombatSecret::VenomstrikeTrap { reborn: true });
                }
                "TB_Bacon_Secrets_02" => effects.push_secret(CombatSecret::SnakeTrap),
                "TB_Bacon_Secrets_04" => effects.push_secret(CombatSecret::SplittingImage),
                "TB_Bacon_Secrets_05" => effects.push_secret(CombatSecret::Effigy),
                "TB_Bacon_Secrets_07" => {
                    effects.push_secret(CombatSecret::AutodefenseMatrix { hits: 1 });
                }
                "TB_Bacon_Secrets_07b" => {
                    effects.push_secret(CombatSecret::AutodefenseMatrix { hits: 2 });
                }
                "TB_Bacon_Secrets_08" => effects.push_secret(CombatSecret::Avenge),
                "TB_Bacon_Secrets_10" => {
                    effects.push_secret(CombatSecret::Redemption { full_health: false });
                }
                "TB_Bacon_Secrets_10b" => {
                    effects.push_secret(CombatSecret::Redemption { full_health: true });
                }
                "TB_Bacon_Secrets_11" => {
                    effects.push_secret(CombatSecret::HandOfSalvation);
                }
                "TB_Bacon_Secrets_12" | "BG27_Anomaly_575t" => {
                    effects.push_secret(CombatSecret::IceBlock);
                    effects.prevents_lethal = true;
                }
                "TB_Bacon_Secrets_14" => {
                    effects.push_secret(CombatSecret::Reckoning);
                }
                "TB_Bacon_Secrets_15" => effects.push_secret(CombatSecret::PackTactics),
                "TB_Bacon_Secrets_15b" => effects.push_secret(CombatSecret::SplittingImage),
                _ => {}
            }
        }
        match card_id {
            BROOD_OF_NOZDORMU => {
                effects.push_start_effect_in_phase(
                    StartPhase::TavernSpell,
                    SideStartEffect::DoubleLeftmostAttack,
                );
            }
            UPPER_HAND => {
                effects.push_start_effect_in_phase(
                    StartPhase::TavernSpell,
                    SideStartEffect::SetRandomEnemyHealthToOne,
                );
            }
            SHARING_IS_CARING => {
                effects.push_start_effect_in_phase(
                    StartPhase::TavernSpell,
                    SideStartEffect::LeftmostGainNearestEnemyStats,
                );
            }
            _ => {}
        }
    }
}
