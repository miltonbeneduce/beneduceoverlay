use crate::{
    Avenge, Deathrattle, FriendlyDeathrattle, OnAllyStatGainEffect, OnBattlecryEffect,
    OnFriendlyAttackEffect, OnFriendlyDeathEffect, OnFriendlyKillEffect,
    OnFriendlyTauntAttackedEffect, OnHandAddEffect, OnLoseShieldEffect, OnRebornEffect,
    OnSummonEffect, OnTakeDamageEffect, RallyEffect, StartOfCombat, StartOfCombatRule,
};
use std::num::NonZeroU8;

fn split_golden(card_id: &str) -> (&str, NonZeroU8) {
    match card_id.strip_suffix("_G") {
        Some(base) => (base, NonZeroU8::new(2).unwrap()),
        None => (card_id, NonZeroU8::new(1).unwrap()),
    }
}

pub(crate) fn start_of_combat(
    _card_id: &str,
    _script_num_1: Option<i64>,
    _script_num_2: Option<i64>,
) -> Option<StartOfCombat> {
    None
}

pub(crate) fn start_of_combat_rule(card_id: &str) -> Option<StartOfCombatRule> {
    let (base, mult) = split_golden(card_id);
    Some(match base {
        "TB_BaconShop_HERO_14_Buddy" => {
            StartOfCombatRule::BuffSelfIfFourTribes { multiplier: mult }
        }
        "BG20_HERO_201_Buddy" => StartOfCombatRule::BuffNeighborsHealthFromAttack {
            both_neighbors: mult.get() == 2,
        },
        "BG21_HERO_030_Buddy" => StartOfCombatRule::CopyLeftmostDeathrattles {
            count: NonZeroU8::new(2).unwrap(),
            copies_per_dr: mult,
        },
        _ => return None,
    })
}

pub(crate) fn rally(_card_id: &str) -> Option<RallyEffect> {
    None
}

pub(crate) fn deathrattle(card_id: &str) -> Option<Deathrattle> {
    let (base, mult) = split_golden(card_id);
    let effect = match base {
        "TB_BaconShop_HERO_76_Buddy" => {
            FriendlyDeathrattle::GrantWindfuryShieldTaunt { count: mult }
        }
        "TB_BaconShop_HERO_41_Buddy" => FriendlyDeathrattle::MakeRightmostGolden { count: mult },
        "TB_BaconShop_HERO_17_Buddy" => FriendlyDeathrattle::ElementiumSquirrelBomb {
            damage_per_mech: 4 * u16::from(mult.get()),
        },
        "TB_BaconShop_HERO_702_Buddy" => FriendlyDeathrattle::SummonRandomUndead {
            count: NonZeroU8::new(2 * mult.get()).unwrap(),
        },
        "BG22_HERO_001_Buddy" => FriendlyDeathrattle::ReplayRememberedElements { repeats: mult },
        "TB_BaconShop_HERO_43_Buddy" => {
            FriendlyDeathrattle::SummonRandomBattlecryAndGet { count: mult }
        }
        "BG25_HERO_100_Buddy" => {
            FriendlyDeathrattle::SummonRandomUndeadCreationAndGet { count: mult }
        }
        _ => return None,
    };
    Some(Deathrattle {
        count: 0,
        friendly_effect: Some(effect),
        ..Deathrattle::default()
    })
}

pub(crate) fn extra_deathrattles(_card_id: &str) -> u8 {
    0
}

pub(crate) fn avenge(_card_id: &str) -> Option<Avenge> {
    None
}

pub(crate) fn trigger_after_combat_only(_card_id: &str) -> bool {
    false
}

pub(crate) fn on_reborn(card_id: &str) -> Option<OnRebornEffect> {
    let (base, mult) = split_golden(card_id);
    match base {
        "TB_BaconShop_HERO_22_Buddy" => Some(OnRebornEffect::Arfus { multiplier: mult }),
        _ => None,
    }
}

pub(crate) fn on_summon(card_id: &str, _script_num_2: Option<i64>) -> Option<OnSummonEffect> {
    let (base, mult) = split_golden(card_id);
    let scale = u16::from(mult.get());
    Some(match base {
        "TB_BaconShop_HERO_92_Buddy" => OnSummonEffect::BabyYShaarj {
            attack: scale,
            health: scale,
        },
        "BG22_HERO_305_Buddy" => OnSummonEffect::ManyWhelps {
            attack: 2 * scale,
            health: 2 * scale,
        },
        "BG23_HERO_201_Buddy" => OnSummonEffect::Tamuzo {
            multiplier: NonZeroU8::new(mult.get() + 1).unwrap(),
        },
        _ => return None,
    })
}

pub(crate) fn on_friendly_attack(card_id: &str) -> Option<OnFriendlyAttackEffect> {
    let (base, mult) = split_golden(card_id);
    match base {
        "TB_BaconShop_HERO_08_Buddy" => Some(OnFriendlyAttackEffect::Eclipsion {
            charges: mult.get(),
        }),
        _ => None,
    }
}

pub(crate) fn on_friendly_death(card_id: &str) -> Option<OnFriendlyDeathEffect> {
    let (base, mult) = split_golden(card_id);
    Some(match base {
        "BG20_HERO_282_Buddy" => OnFriendlyDeathEffect::Monstrosity { multiplier: mult },
        "BG25_HERO_103_Buddy" => OnFriendlyDeathEffect::ShadowyConstruct {
            charges: mult.get(),
        },
        _ => return None,
    })
}

pub(crate) fn on_lose_shield(_card_id: &str) -> Option<OnLoseShieldEffect> {
    None
}

pub(crate) fn on_take_damage(_card_id: &str) -> Option<OnTakeDamageEffect> {
    None
}

pub(crate) fn on_friendly_kill(card_id: &str) -> Option<OnFriendlyKillEffect> {
    let (base, mult) = split_golden(card_id);
    match base {
        "BG20_HERO_100_Buddy" => Some(OnFriendlyKillEffect::BuffSelfHealth {
            health: 3 * u16::from(mult.get()),
        }),
        _ => None,
    }
}

pub(crate) fn on_ally_stat_gain(card_id: &str) -> Option<OnAllyStatGainEffect> {
    let (base, mult) = split_golden(card_id);
    let scale = u16::from(mult.get());
    Some(match base {
        "TB_BaconShop_HERO_52_Buddy" => {
            OnAllyStatGainEffect::BuffAttackerHealthOnAttackGain { health: scale }
        }
        "TB_BaconShop_HERO_29_Buddy" => OnAllyStatGainEffect::BuffSelfOnOtherStatGain {
            attack: scale,
            health: scale,
        },
        "TB_BaconShop_HERO_33_Buddy" => {
            OnAllyStatGainEffect::MirrorAmalgamStatGain { multiplier: mult }
        }
        "TB_BaconShop_HERO_39_Buddy" => {
            OnAllyStatGainEffect::MirrorOtherHealthGain { multiplier: mult }
        }
        _ => return None,
    })
}

pub(crate) fn on_friendly_taunt_attacked(card_id: &str) -> Option<OnFriendlyTauntAttackedEffect> {
    let (base, mult) = split_golden(card_id);
    let scale = u16::from(mult.get());
    match base {
        "TB_BaconShop_HERO_95_Buddy" => Some(OnFriendlyTauntAttackedEffect::BuffWarband {
            attack: scale,
            health: scale,
        }),
        _ => None,
    }
}

pub(crate) fn on_card_added_to_hand(_card_id: &str) -> Option<OnHandAddEffect> {
    None
}

pub(crate) fn on_battlecry_triggered(_card_id: &str) -> Option<OnBattlecryEffect> {
    None
}

pub(crate) fn deathrattle_scaling(_card_id: &str) -> Option<(u16, u16)> {
    None
}

pub(crate) fn immune_while_attacking(_card_id: &str) -> bool {
    false
}
