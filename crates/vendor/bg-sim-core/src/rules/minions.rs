use crate::{
    Avenge, AvengeEffect, BattlecryEffect, CombatStatDoubler, Deathrattle, EternalKnight,
    FriendlyDeathrattle, GrantedDeathrattleKind, InHandStartOfCombat, Keyword,
    OnAllyStatGainEffect, OnBattlecryEffect, OnBloodGemEffect, OnFriendlyAttackEffect,
    OnFriendlyDeathEffect, OnFriendlyKillEffect, OnFriendlyTauntAttackedEffect, OnHandAddEffect,
    OnLoseShieldEffect, OnRebornEffect, OnSelfKillEffect, OnSummonEffect, OnTakeDamageEffect,
    OnTavernSpellEffect, RallyEffect, SanlaynScribe, StartOfCombat, StartOfCombatRule, Tribe,
};
use std::num::NonZeroU8;

pub(crate) fn start_of_combat(
    card_id: &str,
    script_num_1: Option<i64>,
    script_num_2: Option<i64>,
) -> Option<StartOfCombat> {
    let golden = card_id.ends_with("_G");
    let mult = NonZeroU8::new(if golden { 2 } else { 1 }).unwrap();
    let stat = |raw: Option<i64>, default: u16| {
        raw.filter(|&v| v > 0)
            .map_or(default, |v| u16::try_from(v).unwrap_or(u16::MAX))
    };
    Some(match card_id.strip_suffix("_G").unwrap_or(card_id) {
        "BG36_620" => StartOfCombat::DamageOtherMinions {
            damage: 3,
            hits: mult,
        },
        "BG36_849" => {
            if golden {
                StartOfCombat::AttackMultipleTimes { count: mult }
            } else {
                StartOfCombat::AttackImmediately
            }
        }
        "BG36_364" => {
            let scale = u16::from(mult.get());
            StartOfCombat::BuffWarband {
                attack: stat(script_num_1, 4 * scale),
                health: stat(script_num_2, 3 * scale),
            }
        }
        "BG34_Giant_088" => {
            let scale = u16::from(mult.get());
            StartOfCombat::BuffWarband {
                attack: stat(script_num_1, 5 * scale),
                health: stat(script_num_2, 5 * scale),
            }
        }
        _ => return None,
    })
}

pub(crate) fn start_of_combat_rule(card_id: &str) -> Option<StartOfCombatRule> {
    let golden = card_id.ends_with("_G");
    let mult = NonZeroU8::new(if golden { 2 } else { 1 }).unwrap();
    let scale = u16::from(mult.get());
    Some(match card_id.strip_suffix("_G").unwrap_or(card_id) {
        "BG26_963" => StartOfCombatRule::BuffTribe {
            tribe: Tribe::Dragon,
            attack: scale,
            health: scale,
            other_only: true,
        },
        "BG31_810" => StartOfCombatRule::BuffTribe {
            tribe: Tribe::Elemental,
            attack: 4 * scale,
            health: 4 * scale,
            other_only: true,
        },
        "BG26_805" => StartOfCombatRule::BeastCombatAttackAura { attack: scale },
        "BG24_500" => StartOfCombatRule::BuffRandomTribeAndShield {
            tribe: Tribe::Dragon,
            attack: 2,
            health: 2,
            count: mult,
            other_only: true,
        },
        "BG27_556" => StartOfCombatRule::DiremuckSummon { count: mult },
        "BG36_245" => StartOfCombatRule::CastShinyRing {
            count: NonZeroU8::new(2 * mult.get()).unwrap(),
        },
        "BG34_142" => StartOfCombatRule::GainHighestHandAttack { multiplier: mult },
        "BG26_354" => StartOfCombatRule::GainAllHandStats { multiplier: mult },
        "BGDUO_125" => StartOfCombatRule::TransformIntoTeammateHighestHealth { golden },
        "BG31_999" => StartOfCombatRule::DestroyAndSaveForDeathrattle {
            both_neighbors: golden,
        },
        "BG30_119" => StartOfCombatRule::GrantDeathrattle {
            tribe: Some(Tribe::Pirate),
            other_only: true,
            kind: GrantedDeathrattleKind::SummonScallywag { golden },
        },
        "BG34_Giant_029" => StartOfCombatRule::BuffSelfAndNeighborsByTier { multiplier: mult },
        "BG34_Giant_042" => StartOfCombatRule::TransformIntoLeftMinion { golden },
        "BG34_Giant_342" => StartOfCombatRule::GrantUndeadFullReborn {
            both_neighbors: golden,
        },
        "BG34_Giant_370" => StartOfCombatRule::TriggerAllFriendlyDeathrattles { repeats: mult },
        "BG34_Giant_580" => {
            StartOfCombatRule::DamageHighestHealthEnemyByAttack { multiplier: mult }
        }
        "BG34_Giant_597" | "BG31_HERO_802pt4" => {
            StartOfCombatRule::GainAdjacentStats { multiplier: mult }
        }
        "BG34_Giant_599" => StartOfCombatRule::CopyLeftmostDeathrattles {
            count: NonZeroU8::new(2).unwrap(),
            copies_per_dr: mult,
        },
        "BG34_Giant_675" => StartOfCombatRule::BuffSelf {
            attack: 0,
            health: 0,
        },
        "BG34_Giant_684" => StartOfCombatRule::GainDistinctTribeStats {
            count: NonZeroU8::new(3).unwrap(),
            multiplier: mult,
        },
        "BG34_Treasure_994" => {
            let factor = NonZeroU8::new(if golden { 3 } else { 2 }).unwrap();
            StartOfCombatRule::MultiplyOwnStats {
                attack_mult: factor,
                health_mult: factor,
            }
        }
        _ => return None,
    })
}

pub(crate) fn rally(card_id: &str) -> Option<RallyEffect> {
    let golden = card_id.ends_with("_G");
    let copies = NonZeroU8::new(if golden { 2 } else { 1 }).unwrap();
    Some(match card_id.strip_suffix("_G").unwrap_or(card_id) {
        "BG25_016" => RallyEffect::StripTauntAndReborn,
        "BG34_604" => RallyEffect::GainTargetAttack { multiplier: copies },
        "BG27_017" => RallyEffect::DamageTargetAndNeighbors {
            both_neighbors: golden,
        },
        "BG29_888" => RallyEffect::GainAttack {
            attack: 2 * u16::from(copies.get()),
        },
        "BG36_200" => RallyEffect::SummonBats { count: copies },
        "BG36_210" => RallyEffect::SummonTastyLobster { golden },
        "BG36_241" => RallyEffect::MightyDragonbreath { repeats: copies },
        "BG36_333" => RallyEffect::SummonAttackingGolem { multiplier: copies },
        "BG36_207" => RallyEffect::BuffOtherMinions {
            attack: 4 * u16::from(copies.get()),
            health: u16::from(copies.get()),
        },
        "BG36_849" => RallyEffect::GainDivineShield,
        "BG34_Giant_680" => RallyEffect::GainDivineShieldIfGoldenCount {
            min_golden: NonZeroU8::new(4).unwrap(),
        },
        "BG33_318" => RallyEffect::GrantMurlocsVenomous { count: copies },
        "BG20_104" | "BG33_883" | "BG33_886" => RallyEffect::PlayBloodGems {
            count: if card_id.starts_with("BG33_883") {
                NonZeroU8::new(4 * copies.get()).unwrap()
            } else {
                copies
            },
            other_minions: card_id.starts_with("BG20_104"),
        },
        "BG33_885" => RallyEffect::ImproveBloodGems {
            attack: copies.get().into(),
            health: copies.get().into(),
        },
        "BG34_320" => RallyEffect::BuffEachTribeAndImprove {
            attack: 8,
            health: 8,
            step_attack: 8,
            step_health: 8,
            repeats: copies,
        },
        "BG34_925" => RallyEffect::CastChefsChoiceOnRight { repeats: copies },
        "BGDUO_701" => RallyEffect::BuffDeity {
            attack: 4 * u16::from(copies.get()),
            health: 4 * u16::from(copies.get()),
        },
        "BG20_101" | "BG33_822" => RallyEffect::GainHandCards { count: copies },
        "BG36_242" => RallyEffect::GainRandomChromadrake { count: copies },
        "BG34_319" => RallyEffect::GainRandomTier6 { count: copies },
        "BG33_924" => RallyEffect::ImproveTavernSpells {
            attack: 0,
            health: u16::from(copies.get()),
        },
        "BG33_840" => RallyEffect::BuffBeastAttackAndGrantRally {
            attack: 3 * u16::from(copies.get()),
        },
        "BG34_173" => RallyEffect::MagnetizeVolumizer { count: copies },
        "BG34_631" => RallyEffect::SummonAttackingWhelp {
            attack: 3 * u16::from(copies.get()),
            health: 3 * u16::from(copies.get()),
        },
        "BG33_807" => RallyEffect::BuffOtherMinions {
            attack: 5 * u16::from(copies.get()),
            health: 0,
        },
        "BG33_701" => RallyEffect::BuffOtherMinions {
            attack: 2 * u16::from(copies.get()),
            health: 2 * u16::from(copies.get()),
        },
        "BGS_078" | "TB_BaconUps_135" => RallyEffect::TriggerLeftmostDeathrattle {
            repeats: NonZeroU8::new(if card_id == "TB_BaconUps_135" { 2 } else { 1 }).unwrap(),
        },
        "BG34_Giant_041" => {
            RallyEffect::TriggerRightmostBattlecryAndDeathrattle { repeats: copies }
        }
        "BG36_360t5" | "BG36_360_Gt5" => RallyEffect::GainMostCommonTribe {
            count: NonZeroU8::new(if card_id == "BG36_360_Gt5" { 2 } else { 1 }).unwrap(),
        },
        "BG34_Giant_068" => RallyEffect::GrantOtherDivineShield { count: copies },
        "BG34_Giant_102" => RallyEffect::PlayBloodGems {
            count: NonZeroU8::new(2 * copies.get()).unwrap(),
            other_minions: true,
        },
        "BG34_Giant_110" => RallyEffect::MultiplyOwnStats {
            multiplier: NonZeroU8::new(if golden { 3 } else { 2 }).unwrap(),
            charges: 2,
        },
        "BG34_Giant_687" => RallyEffect::SummonBeetles {
            count: copies,
            buff_attack: 2 * u16::from(copies.get()),
            buff_health: 2 * u16::from(copies.get()),
        },
        "BG37_Giant_806" => RallyEffect::ImproveTavernSpells {
            attack: u16::from(copies.get()),
            health: u16::from(copies.get()),
        },
        "BG34_Giant_585" | "BG34_PreMadeChamp_091" | "BG37_327" | "BG37_521" | "BG37_Giant_400" => {
            RallyEffect::GainHandCards { count: copies }
        }
        "BG37_Giant_230" => RallyEffect::GainLockbox,
        "BG37_Giant_304" => RallyEffect::NoOp,
        _ => return None,
    })
}

pub(crate) fn rally_with_tags(
    card_id: &str,
    script_num_1: Option<i64>,
    script_num_2: Option<i64>,
) -> Option<RallyEffect> {
    match card_id {
        "BG34_320" | "BG34_320_G" => {
            let repeats = NonZeroU8::new(if card_id.ends_with("_G") { 2 } else { 1 }).unwrap();
            let attack = script_num_1
                .and_then(|v| u16::try_from(v).ok())
                .filter(|&v| v > 0)
                .unwrap_or(8);
            let health = script_num_2
                .and_then(|v| u16::try_from(v).ok())
                .filter(|&v| v > 0)
                .unwrap_or(8);
            Some(RallyEffect::BuffEachTribeAndImprove {
                attack,
                health,
                step_attack: 8,
                step_health: 8,
                repeats,
            })
        }
        _ => rally(card_id),
    }
}

pub(crate) fn deathrattle(card_id: &str) -> Option<Deathrattle> {
    if matches!(card_id, "BG25_009" | "BG25_009_G") {
        return Some(Deathrattle {
            tier: 2,
            summoned_knight: Some(EternalKnight {
                golden: card_id.ends_with("_G"),
                ..EternalKnight::default()
            }),
            ..Deathrattle::default()
        });
    }
    if matches!(card_id, "BG23_318" | "BG23_318_G") {
        return Some(Deathrattle {
            count: 0,
            destroy_killer: true,
            ..Deathrattle::default()
        });
    }
    use FriendlyDeathrattle::*;
    let effect = match card_id {
        "BG34_690" => Some(ImproveUndeadAttack { attack: 3 }),
        "BG34_690_G" => Some(ImproveUndeadAttack { attack: 6 }),
        "BG33_828" => Some(BuffWarband {
            attack: 8,
            health: 8,
        }),
        "BG33_828_G" => Some(BuffWarband {
            attack: 16,
            health: 16,
        }),
        "BG25_022" => Some(BuffUndead {
            attack: 1,
            health: 2,
        }),
        "BG25_022_G" => Some(BuffUndead {
            attack: 2,
            health: 4,
        }),
        "BG28_309" | "BG28_309_G" => Some(GrantKeyword {
            tribe: Tribe::Undead,
            keyword: Keyword::Reborn,
            count: NonZeroU8::new(if card_id.ends_with("_G") { 2 } else { 1 }).unwrap(),
        }),
        "BGS_040" | "TB_BaconUps_154" => Some(GrantKeyword {
            tribe: Tribe::Dragon,
            keyword: Keyword::DivineShield,
            count: NonZeroU8::new(if card_id == "BGS_040" { 3 } else { 6 }).unwrap(),
        }),
        "BG23_017" => Some(ImproveBloodGems {
            attack: 2,
            health: 1,
        }),
        "BG23_017_G" => Some(ImproveBloodGems {
            attack: 4,
            health: 2,
        }),
        "BG26_160" => Some(ImproveBloodGems {
            attack: 1,
            health: 0,
        }),
        "BG26_160_G" => Some(ImproveBloodGems {
            attack: 2,
            health: 0,
        }),
        "BG26_867" => Some(PlayBloodGemsOnQuilboars {
            gems: NonZeroU8::new(3).unwrap(),
        }),
        "BG26_867_G" => Some(PlayBloodGemsOnQuilboars {
            gems: NonZeroU8::new(6).unwrap(),
        }),
        "BG36_202" => Some(TastyLobster { golden: false }),
        "BG36_202_G" => Some(TastyLobster { golden: true }),
        "BG31_801" | "BG31_803" | "BG36_209" => Some(SummonBeetles {
            count: NonZeroU8::new(1).unwrap(),
            taunt: false,
            buff_attack: 0,
            buff_health: 0,
        }),
        "BG31_801_G" | "BG31_803_G" | "BG36_209_G" => Some(SummonBeetles {
            count: NonZeroU8::new(2).unwrap(),
            taunt: false,
            buff_attack: 0,
            buff_health: 0,
        }),
        "BG31_809" => Some(SummonBeetles {
            count: NonZeroU8::new(1).unwrap(),
            taunt: false,
            buff_attack: 5,
            buff_health: 5,
        }),
        "BG31_809_G" => Some(SummonBeetles {
            count: NonZeroU8::new(2).unwrap(),
            taunt: false,
            buff_attack: 10,
            buff_health: 10,
        }),
        "BGS_018" => Some(BuffBeastsThisCombat {
            attack: 7,
            health: 7,
        }),
        "TB_BaconUps_085" => Some(BuffBeastsThisCombat {
            attack: 14,
            health: 14,
        }),
        "BG34_Giant_362" => Some(BuffBeastsThisCombat {
            attack: 4,
            health: 4,
        }),
        "BG34_Giant_362_G" => Some(BuffBeastsThisCombat {
            attack: 8,
            health: 8,
        }),
        "BG31_835" | "BG31_835_G" => Some(SummonStrikerHand),
        "BGS_008" => Some(SummonRandomDeathrattle {
            count: NonZeroU8::new(2).unwrap(),
        }),
        "TB_BaconUps_057" => Some(SummonRandomDeathrattle {
            count: NonZeroU8::new(4).unwrap(),
        }),
        "BG36_113" => Some(BuffDeity {
            attack: 2,
            health: 1,
        }),
        "BG36_113_G" => Some(BuffDeity {
            attack: 4,
            health: 2,
        }),
        "BGDUO_701" => Some(BuffDeity {
            attack: 4,
            health: 4,
        }),
        "BGDUO_701_G" => Some(BuffDeity {
            attack: 8,
            health: 8,
        }),
        "BG31_999" | "BG31_999_G" => Some(SalvagerResummon),
        "BG31_925" => Some(ShowyCyclist {
            base_attack: 2,
            base_health: 1,
        }),
        "BG31_925_G" => Some(ShowyCyclist {
            base_attack: 4,
            base_health: 2,
        }),
        "BG36_318" => Some(FacelessConverter {
            base_attack: 2,
            base_health: 1,
        }),
        "BG36_318_G" => Some(FacelessConverter {
            base_attack: 4,
            base_health: 2,
        }),
        "BGDUO31_203" | "BGDUO31_203_G" => Some(TeammateGainCard),
        "BGS_061" => Some(SummonSkyPirate {
            count: NonZeroU8::new(1).unwrap(),
            golden: false,
        }),
        "TB_BaconUps_141" => Some(SummonSkyPirate {
            count: NonZeroU8::new(1).unwrap(),
            golden: true,
        }),
        "BG32_172" => Some(SummonAutomaton {
            count: NonZeroU8::new(1).unwrap(),
            golden: false,
        }),
        "BG32_172_G" => Some(SummonAutomaton {
            count: NonZeroU8::new(1).unwrap(),
            golden: true,
        }),
        "BG_BOT_606" => Some(KaboomBot {
            damage: 4,
            bombs: NonZeroU8::new(1).unwrap(),
        }),
        "TB_BaconUps_028" => Some(KaboomBot {
            damage: 4,
            bombs: NonZeroU8::new(2).unwrap(),
        }),
        "BG21_006" => Some(ImpulsiveTrickster {
            repeats: NonZeroU8::new(1).unwrap(),
        }),
        "BG21_006_G" => Some(ImpulsiveTrickster {
            repeats: NonZeroU8::new(2).unwrap(),
        }),
        "BG26_801" => Some(TriggerAdjacentBattlecry {
            both_neighbors: false,
        }),
        "BG26_801_G" | "BG37_Giant_300" => Some(TriggerAdjacentBattlecry {
            both_neighbors: true,
        }),
        "BG37_Giant_300_G" => Some(TriggerAdjacentBattlecryTwice),
        "BG32_824" => Some(BuffOtherTribe {
            tribe: Tribe::Dragon,
            attack: 10,
            health: 0,
        }),
        "BG32_824_G" => Some(BuffOtherTribe {
            tribe: Tribe::Dragon,
            attack: 20,
            health: 0,
        }),
        "BG34_173" => Some(MagnetizeVolumizer {
            count: NonZeroU8::new(1).unwrap(),
        }),
        "BG34_173_G" => Some(MagnetizeVolumizer {
            count: NonZeroU8::new(2).unwrap(),
        }),
        "BG34_402" => Some(BuffWhelpsThisGame {
            attack: 3,
            health: 3,
        }),
        "BG34_402_G" => Some(BuffWhelpsThisGame {
            attack: 6,
            health: 6,
        }),
        "BG33_701" => Some(BuffOtherMinions {
            attack: 2,
            health: 2,
        }),
        "BG33_701_G" => Some(BuffOtherMinions {
            attack: 4,
            health: 4,
        }),
        "BG29_808" => Some(DamageAllAndBuffHealth {
            health: 1,
            damage: 1,
            repeats: NonZeroU8::new(1).unwrap(),
        }),
        "BG29_808_G" => Some(DamageAllAndBuffHealth {
            health: 1,
            damage: 1,
            repeats: NonZeroU8::new(2).unwrap(),
        }),
        "BG36_854"
        | "BG32_820"
        | "BG36_103"
        | "BG36_760"
        | "BG37_Giant_302"
        | "BG37_304"
        | "BG37_514"
        | "BG37_Giant_400"
        | "BG37_Giant_535"
        | "BG37_Giant_816"
        | "BG37_Giant_830"
        | "BG34_Giant_078"
        | "BG34_Giant_204"
        | "BG34_Giant_304"
        | "BG34_Giant_325"
        | "BG34_Giant_326"
        | "BG34_Giant_582"
        | "BG34_Giant_584"
        | "BG34_Giant_588"
        | "BG34_PreMadeChamp_031"
        | "BG34_PreMadeChamp_091"
        | "BG36_731" => Some(GainHandCards {
            count: NonZeroU8::new(1).unwrap(),
        }),
        "BG36_854_G"
        | "BG32_820_G"
        | "BG36_103_G"
        | "BG36_760_G"
        | "BG37_Giant_302_G"
        | "BG37_304_G"
        | "BG37_514_G"
        | "BG37_Giant_400_G"
        | "BG37_Giant_535_G"
        | "BG37_Giant_816_G"
        | "BG37_Giant_830_G"
        | "BG37_326"
        | "BG34_Giant_078_G"
        | "BG34_Giant_204_G"
        | "BG34_Giant_304_G"
        | "BG34_Giant_325_G"
        | "BG34_Giant_326_G"
        | "BG34_Giant_582_G"
        | "BG34_Giant_584_G"
        | "BG34_Giant_588_G"
        | "BG34_PreMadeChamp_031_G"
        | "BG34_PreMadeChamp_091_G"
        | "BG36_731_G" => Some(GainHandCards {
            count: NonZeroU8::new(2).unwrap(),
        }),
        "BG37_Giant_230" | "BG37_Giant_230_G" | "BG36_521" | "BG36_521_G" => Some(GainLockbox),
        "BG34_856"
        | "BG34_856_G"
        | "BG34_Giant_001"
        | "BG34_Giant_001_G"
        | "BG34_PreMadeChamp_067"
        | "BG34_PreMadeChamp_067_G" => Some(NoOp),
        "BG35_881" => Some(GainHandCards {
            count: NonZeroU8::new(1).unwrap(),
        }),
        "BG35_881_G" => Some(GainHandCards {
            count: NonZeroU8::new(2).unwrap(),
        }),
        "BG34_Giant_074t" => Some(SummonRandomTribeAndGet {
            tribe: Tribe::Pirate,
            count: NonZeroU8::new(1).unwrap(),
        }),
        "BG34_Giant_074t_G" => Some(SummonRandomTribeAndGet {
            tribe: Tribe::Pirate,
            count: NonZeroU8::new(2).unwrap(),
        }),
        "BG34_Giant_010" => Some(GiveMaxStatsToRandomAlly {
            repeats: NonZeroU8::new(1).unwrap(),
        }),
        "BG34_Giant_010_G" => Some(GiveMaxStatsToRandomAlly {
            repeats: NonZeroU8::new(2).unwrap(),
        }),
        "BG34_Giant_034" => Some(ImproveTavernSpells {
            attack: 2,
            health: 2,
        }),
        "BG34_Giant_034_G" => Some(ImproveTavernSpells {
            attack: 4,
            health: 4,
        }),
        "BG34_Giant_071" => Some(SummonHighestHealthFromHand {
            count: NonZeroU8::new(1).unwrap(),
            give_divine_shield: true,
            murloc_only: false,
        }),
        "BG34_Giant_071_G" => Some(SummonHighestHealthFromHand {
            count: NonZeroU8::new(2).unwrap(),
            give_divine_shield: true,
            murloc_only: false,
        }),
        "BG34_Giant_306" => Some(ImproveBloodGems {
            attack: 0,
            health: 3,
        }),
        "BG34_Giant_306_G" => Some(ImproveBloodGems {
            attack: 0,
            health: 6,
        }),
        "BG34_Giant_328" => Some(SummonRandomTribeAndGet {
            tribe: Tribe::Pirate,
            count: NonZeroU8::new(4).unwrap(),
        }),
        "BG34_Giant_328_G" => Some(SummonRandomTribeAndGet {
            tribe: Tribe::Pirate,
            count: NonZeroU8::new(8).unwrap(),
        }),
        "BG34_Giant_590" => Some(SummonRandomUndeadCreationAndGet {
            count: NonZeroU8::new(1).unwrap(),
        }),
        "BG34_Giant_590_G" => Some(SummonRandomUndeadCreationAndGet {
            count: NonZeroU8::new(2).unwrap(),
        }),
        "BG34_Giant_592" => Some(GrantWindfuryShieldTaunt {
            count: NonZeroU8::new(1).unwrap(),
        }),
        "BG34_Giant_592_G" => Some(GrantWindfuryShieldTaunt {
            count: NonZeroU8::new(2).unwrap(),
        }),
        "BG34_Giant_608" => Some(PlayBloodGemsOnQuilboars {
            gems: NonZeroU8::new(3).unwrap(),
        }),
        "BG34_Giant_608_G" => Some(PlayBloodGemsOnQuilboars {
            gems: NonZeroU8::new(6).unwrap(),
        }),
        "BG34_Giant_618" => Some(SummonSkeletonsOverflowUndeadAttack {
            count: NonZeroU8::new(5).unwrap(),
            attack: 1,
        }),
        "BG34_Giant_618_G" => Some(SummonSkeletonsOverflowUndeadAttack {
            count: NonZeroU8::new(10).unwrap(),
            attack: 1,
        }),
        "BG34_Giant_674" => Some(SummonImpsWithOwnMaxStats {
            count: NonZeroU8::new(2).unwrap(),
        }),
        "BG34_Giant_674_G" => Some(SummonImpsWithOwnMaxStats {
            count: NonZeroU8::new(4).unwrap(),
        }),
        "BG34_Giant_687" => Some(SummonBeetles {
            count: NonZeroU8::new(1).unwrap(),
            taunt: false,
            buff_attack: 2,
            buff_health: 2,
        }),
        "BG34_Giant_687_G" => Some(SummonBeetles {
            count: NonZeroU8::new(2).unwrap(),
            taunt: false,
            buff_attack: 4,
            buff_health: 4,
        }),
        "BG37_326_G" => Some(GainHandCards {
            count: NonZeroU8::new(4).unwrap(),
        }),
        "BG37_Giant_820" => Some(BuffOtherMinions {
            attack: 0,
            health: 3,
        }),
        "BG37_Giant_820_G" => Some(BuffOtherMinions {
            attack: 0,
            health: 6,
        }),
        "BG37_Giant_822" => Some(GrantUndeadNightmare { golden: false }),
        "BG37_Giant_822_G" => Some(GrantUndeadNightmare { golden: true }),
        "BG37_515" => Some(DiscardTwoSummonReplicator { golden: false }),
        "BG37_515_G" => Some(DiscardTwoSummonReplicator { golden: true }),
        "BG34_171" => Some(GainRandomVolumizer {
            count: NonZeroU8::new(1).unwrap(),
        }),
        "BG34_171_G" => Some(GainRandomVolumizer {
            count: NonZeroU8::new(2).unwrap(),
        }),
        "BG34_319" => Some(GainRandomTier6 {
            count: NonZeroU8::new(1).unwrap(),
        }),
        "BG34_319_G" => Some(GainRandomTier6 {
            count: NonZeroU8::new(2).unwrap(),
        }),
        "BG34_633" => Some(GainRandomChromadrake {
            count: NonZeroU8::new(1).unwrap(),
        }),
        "BG34_633_G" => Some(GainRandomChromadrake {
            count: NonZeroU8::new(2).unwrap(),
        }),
        "BG32_880" => Some(ImproveTavernSpells {
            attack: 1,
            health: 0,
        }),
        "BG32_880_G" => Some(ImproveTavernSpells {
            attack: 2,
            health: 0,
        }),
        "BG36_104" => Some(ImproveTavernSpells {
            attack: 0,
            health: 4,
        }),
        "BG36_104_G" => Some(ImproveTavernSpells {
            attack: 0,
            health: 8,
        }),
        "BG34_Giant_330" => Some(CopyKillerToHand {
            count: NonZeroU8::new(1).unwrap(),
        }),
        "BG34_Giant_330_G" => Some(CopyKillerToHand {
            count: NonZeroU8::new(2).unwrap(),
        }),
        "BG34_920" => Some(CastShiftingTideOnAdjacent {
            both_neighbors: false,
        }),
        "BG34_920_G" => Some(CastShiftingTideOnAdjacent {
            both_neighbors: true,
        }),
        "BG_OG_221" => Some(GainDivineShield {
            count: NonZeroU8::new(1).unwrap(),
        }),
        "TB_BaconUps_014" => Some(GainDivineShield {
            count: NonZeroU8::new(2).unwrap(),
        }),
        "BGS_006" => Some(SummonRandomLegendary),
        "BG26_350" => Some(SummonHighestHealthFromHand {
            count: NonZeroU8::new(1).unwrap(),
            give_divine_shield: false,
            murloc_only: true,
        }),
        "BG26_350_G" => Some(SummonHighestHealthFromHand {
            count: NonZeroU8::new(2).unwrap(),
            give_divine_shield: false,
            murloc_only: true,
        }),
        "BG26_888" => Some(GrantKeyword {
            tribe: Tribe::Murloc,
            keyword: Keyword::Venomous,
            count: NonZeroU8::new(1).unwrap(),
        }),
        "BG26_888_G" => Some(GrantKeyword {
            tribe: Tribe::Murloc,
            keyword: Keyword::Venomous,
            count: NonZeroU8::new(2).unwrap(),
        }),
        "BG34_Giant_031" => Some(Leapfrogger {
            attack: 1,
            health: 1,
        }),
        "BG34_Giant_031_G" => Some(Leapfrogger {
            attack: 2,
            health: 2,
        }),
        "BGFYM_011" => Some(SummonDeadAberrations {
            count: NonZeroU8::new(2).unwrap(),
        }),
        "BGFYM_011_G" => Some(SummonDeadAberrations {
            count: NonZeroU8::new(4).unwrap(),
        }),
        "BGS_012" => Some(SummonFirstDeadMechs {
            count: NonZeroU8::new(2).unwrap(),
        }),
        "TB_BaconUps_087" => Some(SummonFirstDeadMechs {
            count: NonZeroU8::new(4).unwrap(),
        }),
        "BG34_Giant_331" => Some(TriggerAdjacentDeathrattles {
            both_neighbors: false,
        }),
        "BG34_Giant_331_G" => Some(TriggerAdjacentDeathrattles {
            both_neighbors: true,
        }),
        "BG36_360t9" => Some(SummonGolemWithOwnStats),
        "BG36_360_Gt9" => Some(SummonGolemWithDoubleOwnStats),
        _ => None,
    };
    if effect.is_some() {
        return Some(Deathrattle {
            count: 0,
            friendly_effect: effect,
            ..Deathrattle::default()
        });
    }
    let (count, attack, health, tribe, keyword, friendly_attack_buff) = match card_id {
        "BG25_010" => (1, 2, 1, Tribe::Undead, Some(Keyword::Reborn), 0),
        "BG25_010_G" => (2, 2, 1, Tribe::Undead, Some(Keyword::Reborn), 0),
        "BG26_RLK_833" => (1, 3, 3, Tribe::Undead, None, 0),
        "BG26_RLK_833_G" => (1, 6, 6, Tribe::Undead, None, 0),
        "BG36_116" => (1, 0, 2, Tribe::Aberration, Some(Keyword::Taunt), 1),
        "BG36_116_G" => (2, 0, 2, Tribe::Aberration, Some(Keyword::Taunt), 2),
        "BG28_300" => (2, 1, 1, Tribe::Undead, None, 0),
        "BG28_300_G" => (4, 1, 1, Tribe::Undead, None, 0),
        "BG30_125" => (3, 1, 1, Tribe::Undead, None, 0),
        "BG30_125_G" => (6, 1, 1, Tribe::Undead, None, 0),
        "BG29_611" => (1, 1, 1, Tribe::Mech, None, 0),
        "BG29_611_G" => (1, 2, 2, Tribe::Mech, None, 0),
        "BG_BOT_312" => (3, 1, 1, Tribe::Mech, None, 0),
        "TB_BaconUps_032" => (3, 2, 2, Tribe::Mech, None, 0),
        "BG19_010" => return Some(turtle(false)),
        "BG19_010_G" => return Some(turtle(true)),
        "BG35_604" => return Some(rats(false)),
        "BG35_604_G" => return Some(rats(true)),
        "BG34_630" => return Some(attacking_summon(3, 3, 1, Tribe::Dragon)),
        "BG34_630_G" => return Some(attacking_summon(3, 3, 2, Tribe::Dragon)),
        "BG37_Giant_900" | "BG37_Giant_900_G" => {
            return Some(Deathrattle {
                attack: 1,
                health: 1,
                tier: 1,
                count: if card_id.ends_with("_G") { 4 } else { 2 },
                ..Deathrattle::default()
            });
        }
        _ => return None,
    };
    Some(Deathrattle {
        attack,
        health,
        tier: 1,
        count,
        tribes: vec![tribe],
        keywords: keyword.into_iter().collect(),
        friendly_attack_buff,
        ..Deathrattle::default()
    })
}

fn attacking_summon(attack: i32, health: i32, count: u8, tribe: Tribe) -> Deathrattle {
    Deathrattle {
        tribes: vec![tribe],
        attack,
        health,
        count,
        attack_immediately: true,
        ..Deathrattle::default()
    }
}

fn rats(golden: bool) -> Deathrattle {
    let scale = if golden { 2 } else { 1 };
    Deathrattle {
        tribes: vec![Tribe::Beast],
        attack: 3 * scale,
        health: 2 * scale,
        tier: 2,
        count: 2,
        summoned_deathrattle: Some(Box::new(turtle(golden))),
        ..Deathrattle::default()
    }
}

fn turtle(golden: bool) -> Deathrattle {
    let scale = if golden { 2 } else { 1 };
    Deathrattle {
        tribes: vec![Tribe::Beast],
        attack: 2 * scale,
        health: 3 * scale,
        keywords: vec![Keyword::Taunt],
        ..Deathrattle::default()
    }
}

pub(crate) fn extra_deathrattles(card_id: &str) -> u8 {
    match card_id {
        "BG25_354" | "BG34_Giant_376" => 1,
        "BG25_354_G" | "BG34_Giant_376_G" => 2,
        _ => 0,
    }
}

pub(crate) fn shield_dependent_taunt(card_id: &str) -> bool {
    matches!(card_id, "BG34_405" | "BG34_405_G")
}

pub(crate) fn eternal_knight(
    card_id: &str,
    deaths: u32,
    undead_attack_bonus: u32,
) -> Option<EternalKnight> {
    match card_id {
        "BG25_008" | "BG25_008_G" => Some(EternalKnight {
            previous_deaths: deaths,
            golden: card_id.ends_with("_G"),
            undead_attack_bonus,
        }),
        _ => None,
    }
}

pub(crate) fn eternal_tycoon(
    card_id: &str,
    deaths: u32,
    undead_attack_bonus: u32,
) -> Option<Avenge> {
    match card_id {
        "BG34_403" | "BG34_403_G" => Some(Avenge {
            deaths: NonZeroU8::new(5).unwrap(),
            effect: AvengeEffect::SummonEternalKnight(EternalKnight {
                previous_deaths: deaths,
                golden: card_id.ends_with("_G"),
                undead_attack_bonus,
            }),
        }),
        _ => None,
    }
}

pub(crate) fn avenge(card_id: &str) -> Option<Avenge> {
    let (deaths, effect) = match card_id {
        "BG34_405" | "BG34_405_G" => (3, AvengeEffect::DivineShield),
        "BG27_010" | "BG27_010_G" => (5, AvengeEffect::Reborn),
        "BG25_003" | "BG25_003_G" => (4, AvengeEffect::TauntAndReborn),
        "BG33_371" | "BG33_371_G" => (
            5,
            AvengeEffect::ShieldAndAttack {
                attacks: NonZeroU8::new(if card_id.ends_with("_G") { 2 } else { 1 }).unwrap(),
            },
        ),
        "BG25_014" => (
            1,
            AvengeEffect::BuffSelf {
                attack: 1,
                health: 2,
            },
        ),
        "BG25_014_G" => (
            1,
            AvengeEffect::BuffSelf {
                attack: 2,
                health: 4,
            },
        ),
        "BG21_030" => (
            3,
            AvengeEffect::BuffAdjacent {
                attack: 2,
                health: 2,
            },
        ),
        "BG21_030_G" => (
            3,
            AvengeEffect::BuffAdjacent {
                attack: 4,
                health: 4,
            },
        ),
        "BG31_835" => (
            4,
            AvengeEffect::DeathlyStriker {
                count: NonZeroU8::new(1).unwrap(),
            },
        ),
        "BG31_835_G" => (
            4,
            AvengeEffect::DeathlyStriker {
                count: NonZeroU8::new(2).unwrap(),
            },
        ),
        "BG34_732" | "BG34_732_G" => (
            3,
            AvengeEffect::ShareAttack {
                targets: NonZeroU8::new(2).unwrap(),
                repeats: NonZeroU8::new(if card_id.ends_with("_G") { 2 } else { 1 }).unwrap(),
            },
        ),
        "BGDUO_112" | "BGDUO_112_G" => (3, AvengeEffect::TeammateGainCard),
        "BG26_157" | "BG26_157_G" => (
            2,
            AvengeEffect::PlayBloodGemsOnQuilboars {
                gems: NonZeroU8::new(if card_id.ends_with("_G") { 4 } else { 2 }).unwrap(),
            },
        ),
        "BG32_324" | "BG32_324_G" | "BG31_HERO_802pt7" | "BG31_HERO_802pt7_G" => (
            4,
            AvengeEffect::GainHandCards {
                count: NonZeroU8::new(if card_id.ends_with("_G") { 2 } else { 1 }).unwrap(),
            },
        ),
        "BG36_848" | "BG36_848_G" => (
            3,
            AvengeEffect::GainStartingCopy {
                count: NonZeroU8::new(if card_id.ends_with("_G") { 2 } else { 1 }).unwrap(),
            },
        ),
        "BG34_632" | "BG34_632_G" => (
            3,
            AvengeEffect::GainRandomChromadrake {
                count: NonZeroU8::new(if card_id.ends_with("_G") { 2 } else { 1 }).unwrap(),
            },
        ),
        "BG34_PreMadeChamp_020" => (
            1,
            AvengeEffect::BuffTribe {
                tribe: Tribe::Dragon,
                attack: 6,
                health: 4,
            },
        ),
        "BG34_PreMadeChamp_020_G" => (
            1,
            AvengeEffect::BuffTribe {
                tribe: Tribe::Dragon,
                attack: 12,
                health: 8,
            },
        ),
        "BG34_Giant_211"
        | "BG34_Giant_211_G"
        | "BG34_Giant_302"
        | "BG34_Giant_302_G"
        | "BG34_Giant_605"
        | "BG34_Giant_605_G"
        | "BG34_PreMadeChamp_031"
        | "BG34_PreMadeChamp_031_G" => (
            3,
            AvengeEffect::GainHandCards {
                count: NonZeroU8::new(if card_id.ends_with("_G") { 2 } else { 1 }).unwrap(),
            },
        ),
        "BG34_Giant_598" | "BG34_Giant_598_G" => (
            4,
            AvengeEffect::GainHandCards {
                count: NonZeroU8::new(if card_id.ends_with("_G") { 2 } else { 1 }).unwrap(),
            },
        ),
        "BG34_Giant_305" | "BG34_Giant_305_G" => {
            let scale = if card_id.ends_with("_G") { 2 } else { 1 };
            (
                5,
                AvengeEffect::ImproveBloodGemsAndGainCard {
                    attack: scale,
                    health: scale,
                },
            )
        }
        "BG34_Giant_082" | "BG34_Giant_082_G" => (4, AvengeEffect::NoOp),
        _ => return None,
    };
    Some(Avenge {
        deaths: NonZeroU8::new(deaths).unwrap(),
        effect,
    })
}

pub(crate) fn trigger_after_combat_only(card_id: &str) -> bool {
    matches!(
        card_id,
        "BG29_813"
            | "BG29_813_G"
            | "BG34_175"
            | "BG34_175_G"
            | "BG34_Giant_074t"
            | "BG34_Giant_074t_G"
            | "BG34_Giant_314"
            | "BG37_Giant_521"
            | "BG37_Giant_521_G"
            | "BG37_Giant_823"
            | "BG37_Giant_823_G"
            | "BGFYM_000"
            | "BGFYM_000_G"
    )
}

pub(crate) fn triggered_divine_shield(card_id: &str, attack: i32) -> bool {
    matches!(card_id, "BG35_814" | "BG35_814_G") && attack >= 6
}

pub(crate) fn shield_at_6_attack(card_id: &str) -> bool {
    matches!(card_id, "BG35_814" | "BG35_814_G")
}

pub(crate) fn on_reborn(card_id: &str) -> Option<OnRebornEffect> {
    let golden = card_id.ends_with("_G");
    let mult = NonZeroU8::new(if golden { 2 } else { 1 }).unwrap();
    Some(match card_id.strip_suffix("_G").unwrap_or(card_id) {
        "BG36_515" => OnRebornEffect::SnazzyPhantom { multiplier: mult },
        "BG36_514" => OnRebornEffect::BarrierBanshee {
            attack: 8 * u16::from(mult.get()),
            health: 8 * u16::from(mult.get()),
        },
        "BG34_Giant_024" => OnRebornEffect::BuffWarband {
            attack: 2 * u16::from(mult.get()),
            health: 2 * u16::from(mult.get()),
        },
        _ => return None,
    })
}

pub(crate) fn on_summon(card_id: &str, script_num_2: Option<i64>) -> Option<OnSummonEffect> {
    on_summon_with_tags(card_id, None, script_num_2)
}

pub(crate) fn on_summon_with_tags(
    card_id: &str,
    script_num_1: Option<i64>,
    script_num_2: Option<i64>,
) -> Option<OnSummonEffect> {
    if card_id == "BGS_071" {
        return Some(OnSummonEffect::DeflectOBot { attack: 2 });
    }
    if card_id == "TB_BaconUps_123" {
        return Some(OnSummonEffect::DeflectOBot { attack: 4 });
    }
    let golden = card_id.ends_with("_G");
    let scale = if golden { 2_u16 } else { 1_u16 };
    Some(match card_id.strip_suffix("_G").unwrap_or(card_id) {
        "BG26_802" => OnSummonEffect::BananaSlamma {
            multiplier: NonZeroU8::new(if golden { 3 } else { 2 }).unwrap(),
        },
        "BG35_602" => {
            let step = if golden { 6 } else { 3 };
            let bonus = script_num_2
                .and_then(|v| i32::try_from(v).ok())
                .filter(|&v| v > 0)
                .unwrap_or(i32::from(step));
            OnSummonEffect::LurkingLeviathan { bonus, step }
        }
        "BG34_322" => OnSummonEffect::StalwartKodo {
            multiplier: NonZeroU8::new(if golden { 3 } else { 2 }).unwrap(),
            charges: 3,
        },
        "BG34_Giant_595" => OnSummonEffect::Tamuzo {
            multiplier: NonZeroU8::new(if golden { 3 } else { 2 }).unwrap(),
        },
        "BG26_RLK_824" => OnSummonEffect::BuffSummonedTribe {
            tribe: Tribe::Undead,
            attack: scale,
            health: 0,
        },
        "BG34_Giant_654" => OnSummonEffect::BuffWarband {
            attack: 4 * scale,
            health: 0,
        },
        "BG34_PreMadeChamp_004" => {
            let atk = script_num_1
                .and_then(|v| u16::try_from(v).ok())
                .filter(|&v| v > 0)
                .unwrap_or(4 * scale);
            let hp = script_num_2
                .and_then(|v| u16::try_from(v).ok())
                .filter(|&v| v > 0)
                .unwrap_or(4 * scale);
            OnSummonEffect::BuffSummonedTribe {
                tribe: Tribe::Beast,
                attack: atk,
                health: hp,
            }
        }
        _ => return None,
    })
}

pub(crate) fn on_friendly_attack(card_id: &str) -> Option<OnFriendlyAttackEffect> {
    let golden = card_id.ends_with("_G");
    let mult = NonZeroU8::new(if golden { 2 } else { 1 }).unwrap();
    let scale = u16::from(mult.get());
    Some(match card_id.strip_suffix("_G").unwrap_or(card_id) {
        "BG33_430" => OnFriendlyAttackEffect::ProdigiousTusker { gems: mult },
        "BG29_816" => OnFriendlyAttackEffect::RoaringRecruiter {
            attack: 3 * scale,
            health: scale,
        },
        "BG36_211" => OnFriendlyAttackEffect::CageGnawer {
            attack: 2 * scale,
            health: scale,
        },
        "BG36_209" => OnFriendlyAttackEffect::RavagingScorpid {
            attack: 4 * scale,
            health: 4 * scale,
        },
        "BG36_208" => OnFriendlyAttackEffect::Deathstrider { repeats: mult },
        "BG36_102" => OnFriendlyAttackEffect::Devolitionist { multiplier: mult },
        _ => return None,
    })
}

pub(crate) fn on_friendly_death(card_id: &str) -> Option<OnFriendlyDeathEffect> {
    Some(match card_id {
        "BG25_013" => OnFriendlyDeathEffect::RotHideGnoll { attack: 1 },
        "BG25_013_G" => OnFriendlyDeathEffect::RotHideGnoll { attack: 2 },
        "BG34_Giant_581" => OnFriendlyDeathEffect::BuffSelfOnTribeDeath {
            tribe: Tribe::Beast,
            attack: 3,
            health: 4,
        },
        "BG34_Giant_581_G" => OnFriendlyDeathEffect::BuffSelfOnTribeDeath {
            tribe: Tribe::Beast,
            attack: 6,
            health: 8,
        },
        _ => return None,
    })
}

pub(crate) fn on_lose_shield(card_id: &str) -> Option<OnLoseShieldEffect> {
    let scale = if card_id.ends_with("_G") { 2 } else { 1 };
    Some(match card_id.strip_suffix("_G").unwrap_or(card_id) {
        "BG36_364" => OnLoseShieldEffect::ImprovePendingStartOfCombat {
            attack: 4 * scale,
            health: 3 * scale,
        },
        "BG34_Giant_644" => OnLoseShieldEffect::ImproveBloodGems {
            attack: scale,
            health: 0,
        },
        "BG34_Giant_656" => OnLoseShieldEffect::BuffWarband {
            attack: 3 * scale,
            health: 3 * scale,
        },
        "BG37_019" => OnLoseShieldEffect::BuffWarband {
            attack: scale,
            health: scale,
        },
        _ => return None,
    })
}

pub(crate) fn deathrattle_scaling(card_id: &str) -> Option<(u16, u16)> {
    Some(match card_id {
        "BG35_342" => (4, 2),
        "BG35_342_G" => (8, 4),
        "BG34_Giant_202" => (5, 4),
        "BG34_Giant_202_G" => (10, 8),
        _ => return None,
    })
}

pub(crate) fn deathrattle_warband_scaling(
    card_id: &str,
    script_num_1: Option<i64>,
    script_num_2: Option<i64>,
) -> Option<(u16, u16)> {
    let (default_atk, default_hp) = match card_id {
        "BG34_Giant_609" => (4_u16, 3_u16),
        "BG34_Giant_609_G" => (8_u16, 6_u16),
        _ => return None,
    };
    let atk = script_num_1
        .and_then(|v| u16::try_from(v).ok())
        .filter(|&v| v > 0)
        .unwrap_or(default_atk);
    let hp = script_num_2
        .and_then(|v| u16::try_from(v).ok())
        .filter(|&v| v > 0)
        .unwrap_or(default_hp);
    Some((atk, hp))
}

pub(crate) fn other_tribe_attack_aura(card_id: &str) -> Option<(Tribe, u16)> {
    match card_id {
        "BG33_115" => Some((Tribe::Undead, 1)),
        "BG33_115_G" => Some((Tribe::Undead, 2)),
        _ => None,
    }
}

pub(crate) fn untagged_cleave(card_id: &str) -> bool {
    matches!(
        card_id,
        "BG26_817"
            | "BG26_817_G"
            | "BG34_Giant_680"
            | "BG34_Giant_680_G"
            | "BG34_Treasure_994"
            | "BG34_Treasure_994_G"
    )
}

pub(crate) fn immune_while_attacking(card_id: &str) -> bool {
    matches!(
        card_id.strip_suffix("_G").unwrap_or(card_id),
        "BG24_004" | "BG34_Treasure_990"
    )
}

pub(crate) fn excess_damage_cleave(card_id: &str) -> u8 {
    match card_id {
        "BGS_126" => 1,
        "TB_BaconUps_166" => 2,
        _ => 0,
    }
}

pub(crate) fn on_blood_gem(card_id: &str) -> u8 {
    match card_id {
        "BG28_583" => 1,
        "BG28_583_G" => 2,
        _ => 0,
    }
}

pub(crate) fn on_demon_damage(card_id: &str) -> u8 {
    match card_id {
        "BG33_155" => 2,
        "BG33_155_G" => 4,
        _ => 0,
    }
}

pub(crate) fn on_take_damage(card_id: &str) -> Option<OnTakeDamageEffect> {
    let golden = card_id.ends_with("_G");
    let scale = if golden { 2 } else { 1 };
    Some(match card_id.strip_suffix("_G").unwrap_or(card_id) {
        "BG29_300" => OnTakeDamageEffect::BuffRandomHand {
            attack: 2 * scale,
            health: scale,
        },
        "BG29_801" => OnTakeDamageEffect::SummonTauntFledgling {
            attack: 2 * scale,
            health: 2 * scale,
        },
        "BG34_Giant_069" => OnTakeDamageEffect::ImproveBloodGems {
            attack: scale,
            charges: 3,
        },
        "BG34_Giant_081" => OnTakeDamageEffect::ImproveUndeadAttack { attack: scale },
        "BG34_Giant_679" => OnTakeDamageEffect::BuffEachTribe {
            attack: 2,
            health: 1,
            repeats: NonZeroU8::new(if golden { 2 } else { 1 }).unwrap(),
        },
        _ => return None,
    })
}

pub(crate) fn on_friendly_kill(_card_id: &str) -> Option<OnFriendlyKillEffect> {
    None
}

pub(crate) fn on_self_kill(card_id: &str) -> Option<OnSelfKillEffect> {
    let golden = card_id.ends_with("_G");
    let mult = NonZeroU8::new(if golden { 2 } else { 1 }).unwrap();
    let scale = u16::from(mult.get());
    Some(match card_id.strip_suffix("_G").unwrap_or(card_id) {
        "BG27_023" => OnSelfKillEffect::BuffRandomHand {
            attack: 3 * scale,
            health: 3 * scale,
        },
        "BG27_513" => OnSelfKillEffect::BuffRandomHandWithDeadMaxStats {
            multiplier: mult,
            on_attack_only: true,
        },
        _ => return None,
    })
}

pub(crate) fn combat_stat_doubler(card_id: &str) -> Option<CombatStatDoubler> {
    match card_id {
        "BG21_015_G" => Some(CombatStatDoubler::SelfOnly),
        "BG29_813_G" => Some(CombatStatDoubler::AdjacentDragons),
        "BG34_Giant_314_G" => Some(CombatStatDoubler::AllDragons),
        _ => None,
    }
}

pub(crate) fn on_tavern_spell_cast(card_id: &str) -> Option<OnTavernSpellEffect> {
    let golden = card_id.ends_with("_G");
    let mult = NonZeroU8::new(if golden { 2 } else { 1 }).unwrap();
    let scale = u16::from(mult.get());
    Some(match card_id.strip_suffix("_G").unwrap_or(card_id) {
        "BG27_005" => OnTavernSpellEffect::BuffWarband {
            attack: 1,
            health: 0,
            repeats: mult,
        },
        "BG28_741" => OnTavernSpellEffect::BuffDivineShieldMinions { attack: 4 * scale },
        "BG34_692" => OnTavernSpellEffect::ImproveUndeadAttack { attack: 3 * scale },
        "BG36_108" => OnTavernSpellEffect::BuffSelfAndDeity {
            attack: scale,
            health: 2 * scale,
        },
        "BG36_111" => OnTavernSpellEffect::BuffWarbandAndDeity {
            attack: 3 * scale,
            health: 3 * scale,
        },
        _ => return None,
    })
}

pub(crate) fn tavern_spell_aura(card_id: &str) -> (u16, u16) {
    match card_id {
        "BG32_341" => (1, 2),
        "BG32_341_G" => (2, 4),
        "BG35_341" => (1, 1),
        "BG35_341_G" => (2, 2),
        _ => (0, 0),
    }
}

pub(crate) fn targeted_spell_extra_casts(card_id: &str) -> u8 {
    match card_id {
        "BG35_883" => 1,
        "BG35_883_G" => 2,
        _ => 0,
    }
}

pub(crate) fn tavern_spell_scaling(card_id: &str) -> Option<(u16, u16)> {
    match card_id {
        "BG35_921" => Some((2, 1)),
        "BG35_921_G" => Some((4, 2)),
        _ => None,
    }
}

pub(crate) fn on_ally_stat_gain(card_id: &str) -> Option<OnAllyStatGainEffect> {
    match card_id {
        "BG34_Giant_064" => {
            Some(OnAllyStatGainEffect::BuffAttackerHealthOnAttackGain { health: 3 })
        }
        "BG34_Giant_064_G" => {
            Some(OnAllyStatGainEffect::BuffAttackerHealthOnAttackGain { health: 6 })
        }
        "BG37_Giant_820" => Some(OnAllyStatGainEffect::ImproveSelfDrHealth { health: 3 }),
        "BG37_Giant_820_G" => Some(OnAllyStatGainEffect::ImproveSelfDrHealth { health: 6 }),
        _ => None,
    }
}

pub(crate) fn on_friendly_taunt_attacked(_card_id: &str) -> Option<OnFriendlyTauntAttackedEffect> {
    None
}

pub(crate) fn on_card_added_to_hand(card_id: &str) -> Option<OnHandAddEffect> {
    Some(match card_id {
        "BG36_109" => OnHandAddEffect::BuffDeity {
            attack: 5,
            health: 5,
        },
        "BG36_109_G" => OnHandAddEffect::BuffDeity {
            attack: 10,
            health: 10,
        },
        "BG34_Giant_327" => OnHandAddEffect::BuffTribe {
            tribe: Tribe::Pirate,
            attack: 2,
            health: 3,
        },
        "BG34_Giant_327_G" => OnHandAddEffect::BuffTribe {
            tribe: Tribe::Pirate,
            attack: 4,
            health: 6,
        },
        "BG25_032" => OnHandAddEffect::BuffRandomOtherTribe {
            tribe: Tribe::Pirate,
            attack: 2,
            health: 2,
            repeats: NonZeroU8::new(1).unwrap(),
        },
        "BG25_032_G" => OnHandAddEffect::BuffRandomOtherTribe {
            tribe: Tribe::Pirate,
            attack: 2,
            health: 2,
            repeats: NonZeroU8::new(2).unwrap(),
        },
        _ => return None,
    })
}

pub(crate) fn on_battlecry_triggered(card_id: &str) -> Option<OnBattlecryEffect> {
    let scale = match card_id {
        "BGS_041" => 1,
        "TB_BaconUps_109" => 2,
        _ => return None,
    };
    Some(OnBattlecryEffect::BuffTribe {
        tribe: Tribe::Dragon,
        attack: 3 * scale,
        health: 3 * scale,
    })
}

pub(crate) fn battlecry_extra_triggers(card_id: &str) -> u8 {
    match card_id {
        "BG_LOE_077" | "BG34_Giant_376" => 1,
        "TB_BaconUps_045" | "BG34_Giant_376_G" => 2,
        _ => 0,
    }
}

pub(crate) fn spell_extra_casts(card_id: &str) -> u8 {
    match card_id {
        "BG34_922" => 1,
        "BG34_922_G" => 2,
        _ => 0,
    }
}

pub(crate) fn sanlayn_scribe(card_id: &str, deaths: u32) -> Option<SanlaynScribe> {
    let golden = match card_id {
        "BGDUO31_208" => false,
        "BGDUO31_208_G" => true,
        _ => return None,
    };
    Some(SanlaynScribe {
        previous_deaths: deaths,
        golden,
    })
}

pub(crate) fn on_blood_gem_effect(card_id: &str) -> Option<OnBloodGemEffect> {
    match card_id {
        "BG20_102" | "BG20_102_G" => Some(OnBloodGemEffect::GainDivineShield),
        "BG20_106" => Some(OnBloodGemEffect::BuffOtherMinionsAttack { attack: 2 }),
        "BG20_106_G" => Some(OnBloodGemEffect::BuffOtherMinionsAttack { attack: 4 }),
        "BG20_302" => Some(OnBloodGemEffect::PlayOnDistinctTribes {
            count: NonZeroU8::new(1).unwrap(),
        }),
        "BG20_302_G" => Some(OnBloodGemEffect::PlayOnDistinctTribes {
            count: NonZeroU8::new(2).unwrap(),
        }),
        _ => None,
    }
}

pub(crate) fn battlecry_effect(card_id: &str) -> Option<BattlecryEffect> {
    match card_id {
        "BG33_701" => Some(BattlecryEffect::BuffOtherMinions {
            attack: 2,
            health: 2,
        }),
        "BG33_701_G" => Some(BattlecryEffect::BuffOtherMinions {
            attack: 4,
            health: 4,
        }),
        "BG26_963" => Some(BattlecryEffect::BuffOtherTribe {
            tribe: Tribe::Dragon,
            attack: 1,
            health: 1,
        }),
        "BG26_963_G" => Some(BattlecryEffect::BuffOtherTribe {
            tribe: Tribe::Dragon,
            attack: 2,
            health: 2,
        }),
        "BG32_824" => Some(BattlecryEffect::BuffOtherTribe {
            tribe: Tribe::Dragon,
            attack: 10,
            health: 0,
        }),
        "BG32_824_G" => Some(BattlecryEffect::BuffOtherTribe {
            tribe: Tribe::Dragon,
            attack: 20,
            health: 0,
        }),
        "BG34_402" => Some(BattlecryEffect::BuffWhelpsThisGame {
            attack: 3,
            health: 3,
        }),
        "BG34_402_G" => Some(BattlecryEffect::BuffWhelpsThisGame {
            attack: 6,
            health: 6,
        }),
        "BG36_110" => Some(BattlecryEffect::BuffDeity {
            attack: 2,
            health: 1,
        }),
        "BG36_110_G" => Some(BattlecryEffect::BuffDeity {
            attack: 4,
            health: 2,
        }),
        "BGDUO_701" => Some(BattlecryEffect::BuffDeity {
            attack: 4,
            health: 4,
        }),
        "BGDUO_701_G" => Some(BattlecryEffect::BuffDeity {
            attack: 8,
            health: 8,
        }),
        "BG32_820" | "BG35_881" | "BG36_103" => Some(BattlecryEffect::GainHandCards {
            count: NonZeroU8::new(1).unwrap(),
        }),
        "BG32_820_G" | "BG35_881_G" | "BG36_103_G" => Some(BattlecryEffect::GainHandCards {
            count: NonZeroU8::new(2).unwrap(),
        }),
        "BG34_319" => Some(BattlecryEffect::GainRandomTier6 {
            count: NonZeroU8::new(1).unwrap(),
        }),
        "BG34_319_G" => Some(BattlecryEffect::GainRandomTier6 {
            count: NonZeroU8::new(2).unwrap(),
        }),
        "BG34_633" => Some(BattlecryEffect::GainRandomChromadrake {
            count: NonZeroU8::new(1).unwrap(),
        }),
        "BG34_633_G" => Some(BattlecryEffect::GainRandomChromadrake {
            count: NonZeroU8::new(2).unwrap(),
        }),
        _ => None,
    }
}

pub(crate) fn in_hand_soc(card_id: &str) -> Option<InHandStartOfCombat> {
    match card_id {
        "BG32_330" => Some(InHandStartOfCombat::SummonCopy {
            double_stats: false,
        }),
        "BG32_330_G" => Some(InHandStartOfCombat::SummonCopy { double_stats: true }),
        _ => None,
    }
}
