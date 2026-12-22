use crate::{
    BrukanElement, CombatEffects, Deathrattle, FriendlyDeathrattle, SideAvenge, SideAvengeEffect,
    SideStartEffect, SpaceSummon,
};
use bg_state_engine::{CombatSnapshot, EntityState, SideSnapshot};
use std::num::NonZeroU8;

pub(crate) const GLORY_OF_COMBAT: &str = "BG20_HERO_100p";
pub(crate) const SPROUT_IT_OUT: &str = "TB_BaconShop_HP_107";
pub(crate) const WINGMEN: &str = "TB_BaconShop_HP_069";
pub(crate) const WINGMEN_BUFF: &str = "TB_BaconShop_HP_069e";
pub(crate) const FRAGRANT_PHYLACTERY: &str = "BG20_HERO_282p";
pub(crate) const IMPENDING_SACRIFICE: [&str; 2] = ["BG20_HERO_282e2", "BG20_HERO_282pe2"];
pub(crate) const TENTACULAR: &str = "BG23_HERO_201p";
pub(crate) const TENTACULAR_DBF_ID: i64 = 86014;

pub(crate) const ALL_WILL_BURN: &str = "TB_BaconShop_HP_061";
pub(crate) const EMBRACE_YOUR_RAGE: &str = "TB_BaconShop_HP_103";
pub(crate) const EMBRACE_THE_ELEMENTS: &str = "BG22_HERO_001p";
pub(crate) const EARTH_INVOCATION: &str = "BG22_HERO_001p_t1";
pub(crate) const FIRE_INVOCATION: &str = "BG22_HERO_001p_t2";
pub(crate) const WATER_INVOCATION: &str = "BG22_HERO_001p_t3";
pub(crate) const LIGHTNING_INVOCATION: &str = "BG22_HERO_001p_t4";
pub(crate) const BROODMOTHER: &str = "BG22_HERO_305p";
pub(crate) const FROSTWOLF_FERVOR: &str = "BG22_HERO_002p";
pub(crate) const STORMPIKE_STRENGTH: &str = "BG22_HERO_003p";
pub(crate) const GLORIOUS_GLOOP: &str = "BGDUO_HERO_101p";
pub(crate) const GLORIOUS_GLOOP_ENCH: &str = "BGDUO_HERO_101pe2";
pub(crate) const RAPID_REANIMATION: &str = "BG25_HERO_103p";
pub(crate) const RAPID_REANIMATION_ENCH: &str = "BG25_HERO_103pe";
pub(crate) const SWATTING_INSECTS: &str = "TB_BaconShop_HP_086";
pub(crate) const WAX_WARBAND: &str = "TB_BaconShop_HP_037a";

pub(crate) fn is_implemented(card_id: &str) -> bool {
    matches!(
        card_id,
        GLORY_OF_COMBAT
            | SPROUT_IT_OUT
            | SWATTING_INSECTS
            | ALL_WILL_BURN
            | EMBRACE_YOUR_RAGE
            | EMBRACE_THE_ELEMENTS
            | EARTH_INVOCATION
            | FIRE_INVOCATION
            | WATER_INVOCATION
            | LIGHTNING_INVOCATION
            | FROSTWOLF_FERVOR
            | STORMPIKE_STRENGTH
            | GLORIOUS_GLOOP
            | RAPID_REANIMATION
            | WAX_WARBAND
    )
}

pub(crate) fn trigger_after_combat_only(_card_id: &str) -> bool {
    false
}

pub(crate) fn token_deathrattle(card_id: &str) -> Option<Deathrattle> {
    let effect = match card_id {
        "BG21_HERO_030t" => FriendlyDeathrattle::SummonHighestHealthFromHand {
            count: NonZeroU8::new(1).unwrap(),
            give_divine_shield: true,
            murloc_only: false,
        },
        "BG21_HERO_030t_G" => FriendlyDeathrattle::SummonHighestHealthFromHand {
            count: NonZeroU8::new(2).unwrap(),
            give_divine_shield: true,
            murloc_only: false,
        },
        _ => return None,
    };
    Some(Deathrattle {
        count: 0,
        friendly_effect: Some(effect),
        ..Deathrattle::default()
    })
}

pub(crate) fn token_immune_while_attacking(card_id: &str) -> bool {
    matches!(
        card_id.strip_suffix("_G").unwrap_or(card_id),
        "BG31_HERO_811t8"
    )
}

pub(crate) fn fish_copies(card_id: &str) -> u8 {
    match card_id {
        "TB_BaconShop_HP_105t" | "TB_BaconShop_HP_105t_SKIN_A" => 1,
        "TB_BaconUps_307" | "TB_BaconShop_HP_105t_G" | "TB_BaconShop_HP_105t_SKIN_A_G" => 2,
        _ => 0,
    }
}

fn enchanted_slot(
    side: &SideSnapshot,
    power: &EntityState,
    enchantment_id: &str,
) -> Option<NonZeroU8> {
    let target_id = power.script_entity(1);
    let idx = side
        .minions
        .iter()
        .position(|minion| {
            minion
                .enchantments
                .iter()
                .any(|ench| ench.card_id.as_deref() == Some(enchantment_id))
        })
        .or_else(|| {
            target_id.and_then(|id| {
                side.minions
                    .iter()
                    .position(|minion| minion.entity_id == id)
            })
        })?;
    NonZeroU8::new(u8::try_from(idx + 1).ok()?)
}

const UNLOCK_TURN_7: i64 = 7;

pub(crate) fn snapshot_bg_turn(snapshot: &CombatSnapshot) -> Option<i64> {
    snapshot
        .friendly
        .player
        .as_ref()
        .and_then(|p| p.tag_i64("TURN"))
        .filter(|&t| t > 0)
        .or_else(|| {
            snapshot
                .game
                .as_ref()
                .and_then(|g| g.tag_i64("TURN"))
                .filter(|&t| t >= 2)
                .map(|t| t / 2)
        })
}

pub(crate) fn unlock_ready(power: &EntityState, bg_turn: Option<i64>) -> bool {
    // Frostwolf Fervor & Stormpike Strength unlock on Turn 7.
    // Hearthstone sets BACON_HERO_POWER_ACTIVATED=1 and TAG_SCRIPT_DATA_NUM_1=1
    // from Turn 1 onward even while locked, so gate on the BG turn (tag 2029 or
    // snapshot turn) unless the engine explicitly armed the trigger (tag 4984=1).
    let turn = power
        .tag_i64("2029")
        .filter(|&t| t > 0)
        .or_else(|| bg_turn.filter(|&t| t > 0));
    if turn.is_some_and(|t| t < UNLOCK_TURN_7) && power.tag_i64("4984") != Some(1) {
        return false;
    }
    if power.tag_i64("BACON_HERO_POWER_ACTIVATED") == Some(1) {
        power.script_num(1).unwrap_or(1) > 0 && power.script_num(2) != Some(0)
    } else {
        power.script_num(1).is_none_or(|turns| turns <= 0) && power.script_num(2) != Some(0)
    }
}

pub(crate) fn apply_combat_effects(
    snapshot: &CombatSnapshot,
    side: &SideSnapshot,
    effects: &mut CombatEffects,
) {
    let bg_turn = snapshot_bg_turn(snapshot);
    let has = |id: &str| {
        side.hero_powers
            .iter()
            .any(|entity| entity.card_id.as_deref() == Some(id))
    };
    effects.attack_per_kill = has(GLORY_OF_COMBAT).into();
    effects.sprout = has(SPROUT_IT_OUT);

    for power in &side.hero_powers {
        let Some(card_id) = power.card_id.as_deref() else {
            continue;
        };
        match card_id {
            ALL_WILL_BURN => effects.push_start_effect(SideStartEffect::AllWillBurn { attack: 2 }),
            EMBRACE_YOUR_RAGE
                if power.tag_i64("EXHAUSTED") == Some(1)
                    || power.tag_i64("BACON_HERO_POWER_ACTIVATED") == Some(1)
                    || power.script_num(1) == Some(1) =>
            {
                effects.push_start_effect(SideStartEffect::EmbraceYourRage);
            }
            EARTH_INVOCATION => effects.push_start_effect(SideStartEffect::EmbraceTheElements {
                element: BrukanElement::Earth,
            }),
            FIRE_INVOCATION => effects.push_start_effect(SideStartEffect::EmbraceTheElements {
                element: BrukanElement::Fire,
            }),
            WATER_INVOCATION => effects.push_start_effect(SideStartEffect::EmbraceTheElements {
                element: BrukanElement::Water,
            }),
            LIGHTNING_INVOCATION => {
                effects.push_start_effect(SideStartEffect::EmbraceTheElements {
                    element: BrukanElement::Lightning,
                });
            }
            FROSTWOLF_FERVOR if unlock_ready(power, bg_turn) => {
                effects.push_start_effect_in_phase(
                    crate::StartPhase::HeroPower,
                    SideStartEffect::QueueSpaceSummon {
                        summon: SpaceSummon::HighestStatCopy { by_health: false },
                    },
                );
            }
            STORMPIKE_STRENGTH if unlock_ready(power, bg_turn) => {
                effects.push_start_effect_in_phase(
                    crate::StartPhase::HeroPower,
                    SideStartEffect::QueueSpaceSummon {
                        summon: SpaceSummon::HighestStatCopy { by_health: true },
                    },
                );
            }
            GLORIOUS_GLOOP => {
                if let Some(slot) = enchanted_slot(side, power, GLORIOUS_GLOOP_ENCH) {
                    effects.push_start_effect(SideStartEffect::GloriousGloop {
                        slot,
                        golden: power.script_num(2) == Some(1),
                    });
                }
            }
            RAPID_REANIMATION => {
                if let Some(slot) = enchanted_slot(side, power, RAPID_REANIMATION_ENCH) {
                    effects.push_start_effect(SideStartEffect::RapidReanimation { slot });
                }
            }
            SWATTING_INSECTS => effects.push_start_effect(SideStartEffect::SwattingInsects),
            WAX_WARBAND => {
                let stat = power
                    .script_num(3)
                    .and_then(|n| u16::try_from(n).ok())
                    .filter(|&n| n >= 1)
                    .unwrap_or(1);
                effects.push_start_effect(SideStartEffect::WaxWarband {
                    attack: stat,
                    health: stat,
                });
            }
            BROODMOTHER => {
                let stat = power
                    .script_num(1)
                    .and_then(|n| u16::try_from(n).ok())
                    .filter(|&n| n >= 1)
                    .unwrap_or(1);
                effects.push_side_avenge(SideAvenge {
                    deaths: NonZeroU8::new(4).unwrap(),
                    effect: SideAvengeEffect::SummonAttackingWhelp {
                        attack: stat,
                        health: stat,
                        step_attack: 1,
                        step_health: 1,
                    },
                });
            }
            _ => {}
        }
    }
}
