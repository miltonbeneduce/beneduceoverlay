use crate::{
    CombatEffects, GrantedDeathrattleKind, Keyword, SideAvenge, SideAvengeEffect, SideStartEffect,
    SpaceSummon, Tribe,
};
use bg_state_engine::SideSnapshot;
use std::num::NonZeroU8;

// Implemented combat & Start-of-Combat trinkets
pub(crate) const DEATHLY_PHYLACTERY: &str = "BG30_MagicItem_700";
pub(crate) const SLAMMA_STICKER: &str = "BG30_MagicItem_540";
pub(crate) const LIONFISH_PORTRAIT: &str = "BG36_MagicItem_201";
pub(crate) const JAR_O_GEMS: &str = "BG30_MagicItem_546";
pub(crate) const SOUL_FERMENTER: &str = "BG35_MagicItem_732";

const ALL_PURPOSE_KIBBLE: &str = "BG32_MagicItem_200";
const ANCIENT_WISHBONE: &str = "BG30_MagicItem_804";
const ALLIANCE_KEYCHAIN_LESSER: &str = "BG30_MagicItem_433";
const ALLIANCE_KEYCHAIN_GREATER: &str = "BG30_MagicItem_433t";
const ARTISANAL_URN_LESSER: &str = "BG30_MagicItem_989";
const ARTISANAL_URN_GREATER: &str = "BG30_MagicItem_989t";
const ASSEMBLER_PORTRAIT: &str = "BG36_MagicItem_841";
const AUTOMATON_PORTRAIT: &str = "BG30_MagicItem_303";
const BALEFUL_INCENSE: &str = "BG32_MagicItem_360";
const BASSGILL_PORTRAIT: &str = "BG32_MagicItem_301";
const BATTLE_HORN: &str = "BG32_MagicItem_415";
const BEETLE_BAND_LESSER: &str = "BG32_MagicItem_860";
const BEETLE_BAND_GREATER: &str = "BG32_MagicItem_860t";
const BELCHER_PORTRAIT_LESSER: &str = "BG30_MagicItem_432";
const BELCHER_PORTRAIT_GREATER: &str = "BG30_MagicItem_432t";
const BEWITCHED_RIBBON: &str = "BG35_MagicItem_923";
const BIRD_FEEDER_LESSER: &str = "BG32_MagicItem_864";
const BIRD_FEEDER_GREATER: &str = "BG32_MagicItem_864t";
const BLUEGILL_FLIPPERS: &str = "BG32_MagicItem_893";
const BLINGTRONS_SUNGLASSES: &str = "BG30_MagicItem_978";
const BLOOD_AMULET: &str = "BG35_MagicItem_432";
const BLOOD_GOLEM_STICKER: &str = "BG30_MagicItem_442";
const BOOM_CONTROLLER: &str = "BG30_MagicItem_440";
const BRISTLEBACH_PORTRAIT: &str = "BG32_MagicItem_274";
const BRONZEBEARD_PORTRAIT: &str = "BG30_MagicItem_418";
const BRONZE_TIMEPIECE: &str = "BG30_MagicItem_995";
const CEREMONIAL_SWORD: &str = "BG30_MagicItem_925";
const CLOUD_SERPENT_HORN: &str = "BG35_MagicItem_849";
const COMFY_COFFIN_LESSER: &str = "BG30_MagicItem_547";
const COMFY_COFFIN_GREATER: &str = "BG30_MagicItem_547t";
const CONVERTER_PORTRAIT: &str = "BG36_MagicItem_600";
const CORRUPTED_BATON_LESSER: &str = "BG36_MagicItem_404";
const CORRUPTED_BATON_GREATER: &str = "BG36_MagicItem_404t";
const CROCHETED_SUNGILL: &str = "BG32_MagicItem_960";
const CZARINA_PORTRAIT: &str = "BG32_MagicItem_283";
const DAZZLING_DAGGER: &str = "BG32_MagicItem_934";
const DEATHTOUCH_APPLE: &str = "BG35_MagicItem_731";
const DEATHWHISPER_STICKER: &str = "BG36_MagicItem_205";
const DIVINE_SIGNET: &str = "BG32_MagicItem_171";
const DRAGON_SKULL: &str = "BG36_MagicItem_203";
const DRAGONS_EYE: &str = "BG36_MagicItem_215";
const DRAMALOC_STICKER: &str = "BG35_MagicItem_754";
const ECLECTIC_SHRINE: &str = "BG32_MagicItem_280";
const EMERALD_DREAMCATCHER: &str = "BG30_MagicItem_542";
const ETERNAL_PORTRAIT_LESSER: &str = "BG30_MagicItem_301";
const ETERNAL_PORTRAIT_GREATER: &str = "BG36_MagicItem_216";
const EVIL_EXPERIMENT: &str = "BG36_MagicItem_416";
const EYE_OF_DALARAN: &str = "BG30_MagicItem_981";
const FAERIE_DRAGON_SCALE: &str = "BG32_MagicItem_363";
const FANG_ANKLET: &str = "BG35_MagicItem_701";
const FANG_ANKLET_ENCH: &str = "BG35_MagicItem_701pe";
const FERAL_TALISMAN_LESSER: &str = "BG30_MagicItem_880";
const FERAL_TALISMAN_GREATER: &str = "BG30_MagicItem_880t";
const FISHY_STICKER: &str = "BG30_MagicItem_821t2";
const FLAGBEARER_PORTRAIT: &str = "BG30_MagicItem_921";
const FLIGHTY_PORTRAIT: &str = "BG36_MagicItem_820";
const FRIDGE_MAGNET: &str = "BG30_MagicItem_545";
const FUNERAL_WREATH: &str = "BG36_MagicItem_217";
const GILNEAN_THORNED_ROSE: &str = "BG30_MagicItem_864";
const HAMMER_OF_TWILIGHT_LESSER: &str = "BG36_MagicItem_403";
const HAMMER_OF_TWILIGHT_GREATER: &str = "BG36_MagicItem_403t";
const HERALD_STICKER: &str = "BG32_MagicItem_306";
const HOGGY_BANK: &str = "BG30_MagicItem_411";
const HOGWASH_BASIN: &str = "BG32_MagicItem_904";
const HOLY_MALLET: &str = "BG30_MagicItem_902";
const HORDE_KEYCHAIN: &str = "BG30_MagicItem_843t";
const IMPULSIVE_PORTRAIT: &str = "BG32_MagicItem_820";
const IRONFORGE_ANVIL: &str = "BG30_MagicItem_403";
const JARRED_FROSTLING: &str = "BG30_MagicItem_952";
const KABOOM_BOT_PORTRAIT: &str = "BG30_MagicItem_803";
const KARAZHAN_CHESS_SET: &str = "BG30_MagicItem_972";
const LIGHTFEATHER_STICKER: &str = "BG36_MagicItem_213";
const LOREWALKER_SCROLL_LESSER: &str = "BG30_MagicItem_422";
const LOREWALKER_SCROLL_GREATER: &str = "BG30_MagicItem_422t";
const LOVELY_LOCKET: &str = "BG36_MagicItem_211";
const MACAW_PORTRAIT: &str = "BG32_MagicItem_803";
const MAMA_BEAR_STICKER: &str = "BG35_MagicItem_871";
const MECHAGON_ADAPTER: &str = "BG30_MagicItem_910";
const MINDSLASHER_PORTRAIT: &str = "BG36_MagicItem_402";
const MINIATURE_SHIP: &str = "BG35_MagicItem_710";
const MUG_OF_THE_SIRE: &str = "BG30_MagicItem_438t";
const MYRMIDON_STICKER: &str = "BG36_MagicItem_361";
const POWDER_KEG: &str = "BG35_MagicItem_714";
const PROMO_PORTRAIT: &str = "BG30_MagicItem_918";
const PROTECTIVE_RING: &str = "BG35_MagicItem_711";
const QUILLIGRAPHY_SET_LESSER: &str = "BG30_MagicItem_410";
const QUILLIGRAPHY_SET_GREATER: &str = "BG30_MagicItem_410t2";
const REINFORCED_SHIELD: &str = "BG30_MagicItem_886";
const RIVENDARE_PORTRAIT: &str = "BG30_MagicItem_310";
const RUSTY_TRIDENT: &str = "BG30_MagicItem_917";
const SAFETY_PATCH: &str = "BG35_MagicItem_820";
const SCRAPSMITH_PORTRAIT: &str = "BG35_MagicItem_430";
const SHIP_IN_A_BOTTLE: &str = "BG30_MagicItem_407";
const SKY_GOLEM_PORTRAIT: &str = "BG35_MagicItem_740";
const STAFF_OF_THE_SCOURGE: &str = "BG30_MagicItem_437";
const STEGODON_PORTRAIT: &str = "BG35_MagicItem_702";
const STHARA_STICKER: &str = "BG32_MagicItem_907";
const SUMMONING_SPHERE: &str = "BGDUO_MagicItem_003";
const THORNSPIKE_PAULDRON: &str = "BG35_MagicItem_431t";
const TIDE_RAISER_PORTRAIT: &str = "BG35_MagicItem_922";
const TIGER_CARVING_LESSER: &str = "BG30_MagicItem_427";
const TIGER_CARVING_GREATER: &str = "BG30_MagicItem_427t";
const TINYFIN_ONESIE: &str = "BG30_MagicItem_441";
const TRAINING_CERTIFICATE: &str = "BG30_MagicItem_962";
const TRUSTY_CROWBAR: &str = "BG35_MagicItem_713";
const TWIN_SKY_LANTERNS_LESSER: &str = "BG30_MagicItem_822";
const TWIN_SKY_LANTERNS_GREATER: &str = "BG30_MagicItem_822t2";
const UNHOLY_SANCTUM_LESSER: &str = "BG32_MagicItem_862";
const UNHOLY_SANCTUM_GREATER: &str = "BG32_MagicItem_862t";
const VALDRAKKEN_WIND_CHIMES: &str = "BG32_MagicItem_365";
const VALOROUS_MEDALLION_LESSER: &str = "BG30_MagicItem_970";
const VALOROUS_MEDALLION_GREATER: &str = "BG30_MagicItem_970t";
const VASHJIR_ANEMONE: &str = "BG32_MagicItem_932";
const WICKED_TOME_LESSER: &str = "BG32_MagicItem_270";
const WICKED_TOME_GREATER: &str = "BG32_MagicItem_270t";
const WIZARDS_PIPE: &str = "BG32_MagicItem_281";
const YULON_STICKER: &str = "BG32_MagicItem_419";

// Keep Conductor Portrait and Snarky Portrait out of `is_implemented` so `NoCombatEffect` stays intact,
// and keep Soul Fermenter out until its SoC/replay carryover hooks are completed.
const CONDUCTOR_PORTRAIT: &str = "BG30_MagicItem_402";
const RYLAK_PORTRAIT: &str = "BG35_MagicItem_834";
const SNARKY_PORTRAIT: &str = "BG36_MagicItem_450";

pub(crate) fn is_implemented(card_id: &str) -> bool {
    matches!(
        card_id,
        DEATHLY_PHYLACTERY
            | SLAMMA_STICKER
            | JAR_O_GEMS
            | LIONFISH_PORTRAIT
            | ALL_PURPOSE_KIBBLE
            | ANCIENT_WISHBONE
            | ALLIANCE_KEYCHAIN_LESSER
            | ALLIANCE_KEYCHAIN_GREATER
            | ARTISANAL_URN_LESSER
            | ARTISANAL_URN_GREATER
            | ASSEMBLER_PORTRAIT
            | AUTOMATON_PORTRAIT
            | BALEFUL_INCENSE
            | BASSGILL_PORTRAIT
            | BATTLE_HORN
            | BEETLE_BAND_LESSER
            | BEETLE_BAND_GREATER
            | BELCHER_PORTRAIT_LESSER
            | BELCHER_PORTRAIT_GREATER
            | BEWITCHED_RIBBON
            | BIRD_FEEDER_LESSER
            | BIRD_FEEDER_GREATER
            | BLINGTRONS_SUNGLASSES
            | BLOOD_AMULET
            | BLOOD_GOLEM_STICKER
            | BLUEGILL_FLIPPERS
            | BOOM_CONTROLLER
            | BRISTLEBACH_PORTRAIT
            | BRONZEBEARD_PORTRAIT
            | BRONZE_TIMEPIECE
            | CEREMONIAL_SWORD
            | CLOUD_SERPENT_HORN
            | COMFY_COFFIN_LESSER
            | COMFY_COFFIN_GREATER
            | CONVERTER_PORTRAIT
            | CORRUPTED_BATON_LESSER
            | CORRUPTED_BATON_GREATER
            | CROCHETED_SUNGILL
            | CZARINA_PORTRAIT
            | DAZZLING_DAGGER
            | DEATHTOUCH_APPLE
            | DEATHWHISPER_STICKER
            | DIVINE_SIGNET
            | DRAGON_SKULL
            | DRAGONS_EYE
            | DRAMALOC_STICKER
            | ECLECTIC_SHRINE
            | EMERALD_DREAMCATCHER
            | ETERNAL_PORTRAIT_LESSER
            | ETERNAL_PORTRAIT_GREATER
            | EVIL_EXPERIMENT
            | EYE_OF_DALARAN
            | FAERIE_DRAGON_SCALE
            | FANG_ANKLET
            | FERAL_TALISMAN_LESSER
            | FERAL_TALISMAN_GREATER
            | FISHY_STICKER
            | FLAGBEARER_PORTRAIT
            | FLIGHTY_PORTRAIT
            | FRIDGE_MAGNET
            | FUNERAL_WREATH
            | GILNEAN_THORNED_ROSE
            | HAMMER_OF_TWILIGHT_LESSER
            | HAMMER_OF_TWILIGHT_GREATER
            | HERALD_STICKER
            | HOGGY_BANK
            | HOGWASH_BASIN
            | HOLY_MALLET
            | HORDE_KEYCHAIN
            | IMPULSIVE_PORTRAIT
            | IRONFORGE_ANVIL
            | JARRED_FROSTLING
            | KABOOM_BOT_PORTRAIT
            | KARAZHAN_CHESS_SET
            | LIGHTFEATHER_STICKER
            | LOREWALKER_SCROLL_LESSER
            | LOREWALKER_SCROLL_GREATER
            | LOVELY_LOCKET
            | MACAW_PORTRAIT
            | MAMA_BEAR_STICKER
            | MECHAGON_ADAPTER
            | MINDSLASHER_PORTRAIT
            | MINIATURE_SHIP
            | MUG_OF_THE_SIRE
            | MYRMIDON_STICKER
            | POWDER_KEG
            | PROMO_PORTRAIT
            | PROTECTIVE_RING
            | QUILLIGRAPHY_SET_LESSER
            | QUILLIGRAPHY_SET_GREATER
            | REINFORCED_SHIELD
            | RIVENDARE_PORTRAIT
            | RUSTY_TRIDENT
            | RYLAK_PORTRAIT
            | SAFETY_PATCH
            | SCRAPSMITH_PORTRAIT
            | SHIP_IN_A_BOTTLE
            | SKY_GOLEM_PORTRAIT
            | STAFF_OF_THE_SCOURGE
            | STEGODON_PORTRAIT
            | STHARA_STICKER
            | SUMMONING_SPHERE
            | THORNSPIKE_PAULDRON
            | TIDE_RAISER_PORTRAIT
            | TIGER_CARVING_LESSER
            | TIGER_CARVING_GREATER
            | TINYFIN_ONESIE
            | TRAINING_CERTIFICATE
            | TRUSTY_CROWBAR
            | TWIN_SKY_LANTERNS_LESSER
            | TWIN_SKY_LANTERNS_GREATER
            | UNHOLY_SANCTUM_LESSER
            | UNHOLY_SANCTUM_GREATER
            | VALDRAKKEN_WIND_CHIMES
            | VALOROUS_MEDALLION_LESSER
            | VALOROUS_MEDALLION_GREATER
            | VASHJIR_ANEMONE
            | WICKED_TOME_LESSER
            | WICKED_TOME_GREATER
            | WIZARDS_PIPE
            | YULON_STICKER
    )
}

fn add_u16_pair(dst: &mut (u16, u16), attack: u16, health: u16) {
    dst.0 = dst.0.saturating_add(attack);
    dst.1 = dst.1.saturating_add(health);
}

fn add_all_aura(effects: &mut CombatEffects, attack: i32, health: i32) {
    effects.combat_aura.all_attack = effects.combat_aura.all_attack.saturating_add(attack);
    effects.combat_aura.all_health = effects.combat_aura.all_health.saturating_add(health);
}

fn positive_u16_pair(attack: i64, health: i64) -> Option<(u16, u16)> {
    let atk = u16::try_from(attack).ok().filter(|&v| v > 0)?;
    let hp = u16::try_from(health).ok().filter(|&v| v > 0)?;
    Some((atk, hp))
}

fn nz(value: u8) -> NonZeroU8 {
    NonZeroU8::new(value).expect("non-zero constant")
}

pub(crate) fn apply_combat_effects(side: &SideSnapshot, effects: &mut CombatEffects) {
    let spells_steps = side.spells_cast_this_game().unwrap_or(0) / 4;
    let discards = side.discards_this_game().unwrap_or(0);
    let mut extra_automatons = 0_u32;

    for trinket in &side.trinkets {
        let Some(card_id) = trinket.card_id.as_deref() else {
            continue;
        };
        match card_id {
            // Combat auras
            ARTISANAL_URN_LESSER => {
                effects.combat_aura.undead_attack =
                    effects.combat_aura.undead_attack.saturating_add(3);
            }
            ARTISANAL_URN_GREATER => {
                effects.combat_aura.undead_attack =
                    effects.combat_aura.undead_attack.saturating_add(20);
            }
            FERAL_TALISMAN_LESSER => add_all_aura(effects, 2, 1),
            FERAL_TALISMAN_GREATER => add_all_aura(effects, 8, 5),
            HORDE_KEYCHAIN => {
                effects.combat_aura.tier3_or_lower_attack =
                    effects.combat_aura.tier3_or_lower_attack.saturating_add(7);
                effects.combat_aura.tier3_or_lower_health =
                    effects.combat_aura.tier3_or_lower_health.saturating_add(5);
            }
            FLAGBEARER_PORTRAIT => {
                effects.combat_aura.sky_pirate_attack =
                    effects.combat_aura.sky_pirate_attack.saturating_add(6);
            }
            DAZZLING_DAGGER => {
                let atk = i32::try_from(spells_steps)
                    .unwrap_or(i32::MAX)
                    .saturating_add(1);
                add_all_aura(effects, atk, 0);
            }
            HAMMER_OF_TWILIGHT_LESSER => {
                let atk = i32::try_from(discards)
                    .unwrap_or(i32::MAX)
                    .saturating_add(1);
                add_all_aura(effects, atk, 0);
            }
            HAMMER_OF_TWILIGHT_GREATER => {
                let steps = i32::try_from(discards)
                    .unwrap_or(i32::MAX)
                    .saturating_add(1);
                add_all_aura(effects, 2_i32.saturating_mul(steps), steps);
            }

            // Reactive CombatEffects
            DEATHLY_PHYLACTERY => {
                effects.deathly_phylactery_charges =
                    effects.deathly_phylactery_charges.saturating_add(1);
            }
            SLAMMA_STICKER => {
                effects.slamma_sticker_count = effects.slamma_sticker_count.saturating_add(1);
            }
            LIONFISH_PORTRAIT => {
                effects.lionfish_portrait_count = effects.lionfish_portrait_count.saturating_add(1);
            }
            JAR_O_GEMS => {
                effects.jar_o_gems_count = effects.jar_o_gems_count.saturating_add(1);
            }
            BELCHER_PORTRAIT_LESSER => add_u16_pair(&mut effects.belcher_portrait_bonus, 4, 4),
            BELCHER_PORTRAIT_GREATER => add_u16_pair(&mut effects.belcher_portrait_bonus, 14, 14),
            TIGER_CARVING_LESSER => add_u16_pair(&mut effects.tiger_carving_bonus, 3, 1),
            TIGER_CARVING_GREATER => add_u16_pair(&mut effects.tiger_carving_bonus, 6, 2),
            MUG_OF_THE_SIRE => {
                effects.overflow_attack_buff = effects.overflow_attack_buff.saturating_add(5);
            }
            FANG_ANKLET => {
                let (atk, hp) = trinket
                    .script_num(1)
                    .zip(trinket.script_num(2))
                    .and_then(|(a, h)| positive_u16_pair(a, h))
                    .or_else(|| {
                        side.player_counter_pair(FANG_ANKLET_ENCH)
                            .and_then(|(a, h)| positive_u16_pair(i64::from(a), i64::from(h)))
                    })
                    .unwrap_or((1, 1));
                add_u16_pair(&mut effects.fang_anklet_bonus, atk, hp);
                effects.fang_anklet_stacks = effects.fang_anklet_stacks.saturating_add(1);
                effects.push_start_effect(SideStartEffect::BuffTribe {
                    tribe: Tribe::Beast,
                    attack: atk,
                    health: hp,
                });
            }
            MAMA_BEAR_STICKER => {
                effects.mama_bear_beasts = effects.mama_bear_beasts.saturating_add(7);
            }
            BASSGILL_PORTRAIT => effects.bassgill_portrait = true,
            BLINGTRONS_SUNGLASSES => effects.blingtron_sunglasses = true,
            REINFORCED_SHIELD => {
                effects.reinforced_shield_charges =
                    effects.reinforced_shield_charges.saturating_add(5);
            }
            TWIN_SKY_LANTERNS_LESSER => {
                effects.twin_lanterns_charges = effects.twin_lanterns_charges.saturating_add(1);
            }
            TWIN_SKY_LANTERNS_GREATER => {
                effects.twin_lanterns_charges = effects.twin_lanterns_charges.saturating_add(2);
            }
            ALLIANCE_KEYCHAIN_LESSER => {
                effects.first_death_share_stats = effects.first_death_share_stats.saturating_add(1);
            }
            ALLIANCE_KEYCHAIN_GREATER => {
                effects.first_death_share_stats = effects.first_death_share_stats.saturating_add(2);
            }
            BLOOD_GOLEM_STICKER => effects.blood_golem_sticker = true,
            ETERNAL_PORTRAIT_GREATER => {
                add_u16_pair(&mut effects.eternal_portrait_undead_buff, 4, 2);
            }
            SCRAPSMITH_PORTRAIT => effects.scrapsmith_portrait = true,
            SNARKY_PORTRAIT => {
                let bonus = trinket
                    .script_num(1)
                    .and_then(|v| u16::try_from(v).ok())
                    .filter(|&v| v > 0)
                    .unwrap_or(4);
                effects.snarky_portrait_bonus = effects.snarky_portrait_bonus.saturating_add(bonus);
            }
            STHARA_STICKER => effects.sthara_sticker = true,
            BOOM_CONTROLLER => effects.boom_controller = true,
            EVIL_EXPERIMENT => effects.evil_experiment = true,
            MECHAGON_ADAPTER => {
                effects.mechagon_adapter_charges =
                    effects.mechagon_adapter_charges.saturating_add(3);
            }
            BLOOD_AMULET => {
                effects.blood_amulet_count = effects.blood_amulet_count.saturating_add(1);
            }
            THORNSPIKE_PAULDRON => {
                effects.thornspike_pauldron_count =
                    effects.thornspike_pauldron_count.saturating_add(1);
            }
            UNHOLY_SANCTUM_LESSER => add_u16_pair(&mut effects.unholy_sanctum_bonus, 2, 2),
            UNHOLY_SANCTUM_GREATER => add_u16_pair(&mut effects.unholy_sanctum_bonus, 6, 4),
            TRUSTY_CROWBAR => {
                effects.trusty_crowbar_buff = effects.trusty_crowbar_buff.saturating_add(20);
            }
            DRAGON_SKULL => {
                effects.dragon_skull_buff = effects.dragon_skull_buff.saturating_add(5);
            }
            CONDUCTOR_PORTRAIT => effects.conductor_portrait = true,
            VALDRAKKEN_WIND_CHIMES => {
                effects.soc_extra_triggers = effects.soc_extra_triggers.saturating_add(1);
            }
            PROMO_PORTRAIT => {
                effects.first_soc_extra_triggers =
                    effects.first_soc_extra_triggers.saturating_add(1);
            }
            ALL_PURPOSE_KIBBLE => {
                let atk = trinket
                    .script_num(1)
                    .and_then(|v| u16::try_from(v).ok())
                    .filter(|&v| v > 0)
                    .unwrap_or(4);
                effects.kibble_beast_attack = effects.kibble_beast_attack.saturating_add(atk);
                effects.kibble_stacks = effects.kibble_stacks.saturating_add(1);
            }
            CEREMONIAL_SWORD => {
                effects.ceremonial_sword_attack = effects.ceremonial_sword_attack.saturating_add(4);
            }
            FAERIE_DRAGON_SCALE => {
                effects.faerie_dragon_scale_charges =
                    effects.faerie_dragon_scale_charges.saturating_add(3);
            }
            DEATHTOUCH_APPLE => {
                effects.deathtouch_apple_charges =
                    effects.deathtouch_apple_charges.saturating_add(3);
            }
            DEATHWHISPER_STICKER => {
                add_u16_pair(&mut effects.deathwhisper_sticker_bonus, 2, 2);
            }
            BEWITCHED_RIBBON => {
                add_u16_pair(&mut effects.bewitched_ribbon_bonus, 2, 2);
            }
            DRAGONS_EYE => {
                effects.dragons_battlecry_extra = effects.dragons_battlecry_extra.saturating_add(1);
            }
            KABOOM_BOT_PORTRAIT => {
                effects.kaboom_bot_bonus = effects.kaboom_bot_bonus.saturating_add(10);
            }
            IMPULSIVE_PORTRAIT => effects.impulsive_adjacent = true,
            BRISTLEBACH_PORTRAIT => effects.bristlebach_portrait = true,
            MACAW_PORTRAIT => effects.macaw_portrait = true,
            ANCIENT_WISHBONE => {
                effects.hero_power_extra_triggers =
                    effects.hero_power_extra_triggers.saturating_add(1);
            }
            CZARINA_PORTRAIT => effects.czarina_gives_health = true,
            MINDSLASHER_PORTRAIT => effects.mindslasher_adjacent = true,
            COMFY_COFFIN_LESSER => {
                effects.comfy_coffin_undead_attack =
                    effects.comfy_coffin_undead_attack.saturating_add(1);
            }
            COMFY_COFFIN_GREATER => {
                effects.comfy_coffin_undead_attack =
                    effects.comfy_coffin_undead_attack.saturating_add(2);
            }
            MINIATURE_SHIP => add_u16_pair(&mut effects.miniature_ship_bonus, 4, 4),
            WIZARDS_PIPE => add_u16_pair(&mut effects.wizards_pipe_bonus, 4, 4),
            CORRUPTED_BATON_LESSER => add_u16_pair(&mut effects.corrupted_baton_bonus, 4, 4),
            CORRUPTED_BATON_GREATER => add_u16_pair(&mut effects.corrupted_baton_bonus, 10, 10),
            BLUEGILL_FLIPPERS => add_u16_pair(&mut effects.bluegill_flippers_bonus, 3, 3),
            FLIGHTY_PORTRAIT => add_u16_pair(&mut effects.flighty_portrait_bonus, 3, 3),
            LOREWALKER_SCROLL_LESSER => add_u16_pair(&mut effects.lorewalker_scroll_bonus, 4, 4),
            LOREWALKER_SCROLL_GREATER => add_u16_pair(&mut effects.lorewalker_scroll_bonus, 10, 10),
            LOVELY_LOCKET => effects.lovely_locket = true,
            TIDE_RAISER_PORTRAIT => {
                effects.tide_raiser_portrait_charges =
                    effects.tide_raiser_portrait_charges.saturating_add(3);
            }
            EYE_OF_DALARAN => effects.eye_of_dalaran = true,
            DIVINE_SIGNET => {
                effects.divine_signet_charges = effects.divine_signet_charges.saturating_add(4);
            }
            FUNERAL_WREATH => {
                effects.funeral_wreath_charges = effects.funeral_wreath_charges.saturating_add(3);
            }
            // Safety Patch puts Ice Block (`TB_Bacon_Secrets_12`) into the active `SECRET` zone
            // until triggered; lethal prevention is governed by that secret's presence.
            SAFETY_PATCH => {}
            BRONZEBEARD_PORTRAIT => effects.bronzebeard_portrait = true,

            // Side Avenge trinkets
            BATTLE_HORN => {
                effects.push_side_avenge(SideAvenge {
                    deaths: nz(2),
                    effect: SideAvengeEffect::TriggerFriendlyBattlecry,
                });
            }
            BEETLE_BAND_LESSER => {
                effects.push_side_avenge(SideAvenge {
                    deaths: nz(5),
                    effect: SideAvengeEffect::SummonTauntBeetles { count: nz(1) },
                });
            }
            BEETLE_BAND_GREATER => {
                effects.push_side_avenge(SideAvenge {
                    deaths: nz(8),
                    effect: SideAvengeEffect::SummonTauntBeetles { count: nz(2) },
                });
            }
            BIRD_FEEDER_LESSER => {
                effects.push_side_avenge(SideAvenge {
                    deaths: nz(2),
                    effect: SideAvengeEffect::BuffWarband {
                        attack: 1,
                        health: 1,
                    },
                });
            }
            BIRD_FEEDER_GREATER => {
                effects.push_side_avenge(SideAvenge {
                    deaths: nz(2),
                    effect: SideAvengeEffect::BuffWarband {
                        attack: 4,
                        health: 4,
                    },
                });
            }
            CLOUD_SERPENT_HORN => {
                effects.push_side_avenge(SideAvenge {
                    deaths: nz(3),
                    effect: SideAvengeEffect::ShareRightmostAttackToDragon,
                });
            }
            GILNEAN_THORNED_ROSE => {
                effects.push_side_avenge(SideAvenge {
                    deaths: nz(3),
                    effect: SideAvengeEffect::BuffWarbandAndDamage {
                        attack: 4,
                        health: 5,
                        damage: 1,
                    },
                });
            }
            QUILLIGRAPHY_SET_LESSER => {
                effects.push_side_avenge(SideAvenge {
                    deaths: nz(3),
                    effect: SideAvengeEffect::ImproveBloodGems {
                        attack: 0,
                        health: 1,
                    },
                });
            }
            QUILLIGRAPHY_SET_GREATER => {
                effects.push_side_avenge(SideAvenge {
                    deaths: nz(4),
                    effect: SideAvengeEffect::ImproveBloodGems {
                        attack: 1,
                        health: 1,
                    },
                });
            }
            STAFF_OF_THE_SCOURGE => {
                effects.push_side_avenge(SideAvenge {
                    deaths: nz(5),
                    effect: SideAvengeEffect::GiveRandomUndeadReborn,
                });
            }
            WICKED_TOME_LESSER => {
                effects.push_side_avenge(SideAvenge {
                    deaths: nz(3),
                    effect: SideAvengeEffect::ImproveTavernSpells {
                        attack: 1,
                        health: 0,
                    },
                });
            }
            WICKED_TOME_GREATER => {
                effects.push_side_avenge(SideAvenge {
                    deaths: nz(4),
                    effect: SideAvengeEffect::ImproveTavernSpells {
                        attack: 1,
                        health: 1,
                    },
                });
            }
            FRIDGE_MAGNET => {
                effects.push_side_avenge(SideAvenge {
                    deaths: nz(3),
                    effect: SideAvengeEffect::GainRandomMagnetic,
                });
            }

            // Start-of-Combat SideStartEffects
            ASSEMBLER_PORTRAIT => {
                effects.push_start_effect(SideStartEffect::MagnetizeAllMechs {
                    attack: 2,
                    health: 2,
                });
                effects.push_start_effect(SideStartEffect::GrantDeathrattle {
                    tribe: Some(Tribe::Mech),
                    limit: None,
                    kind: GrantedDeathrattleKind::SummonAutomaton { golden: false },
                });
            }
            AUTOMATON_PORTRAIT => {
                let prior = side
                    .automatons_summoned()
                    .unwrap_or(0)
                    .saturating_add(extra_automatons);
                extra_automatons = extra_automatons.saturating_add(1);
                let atk = i32::try_from(prior.saturating_mul(3)).unwrap_or(i32::MAX);
                let hp = i32::try_from(prior.saturating_mul(2)).unwrap_or(i32::MAX);
                effects.push_start_effect(SideStartEffect::QueueSpaceSummon {
                    summon: SpaceSummon::AncestralAutomaton { bonus: (atk, hp) },
                });
            }
            BALEFUL_INCENSE => {
                effects.push_start_effect(SideStartEffect::GiveEdgesKeyword {
                    tribe: Some(Tribe::Undead),
                    keyword: Keyword::Reborn,
                });
            }
            BRONZE_TIMEPIECE => effects.push_start_effect(SideStartEffect::SetHealthHalfAttack),
            CONVERTER_PORTRAIT => {
                effects.push_start_effect(SideStartEffect::GiveFacelessConvertersReborn);
            }
            CROCHETED_SUNGILL => {
                effects.push_start_effect(SideStartEffect::CrochetedSungill {
                    attack: 4,
                    health: 4,
                });
            }
            DRAMALOC_STICKER => {
                effects.push_start_effect(SideStartEffect::BuffMurlocsWithHighestHandAttack);
            }
            ECLECTIC_SHRINE => {
                let (atk, hp) = trinket
                    .script_num(1)
                    .zip(trinket.script_num(2))
                    .and_then(|(a, h)| positive_u16_pair(a, h))
                    .filter(|&(a, h)| a >= 3 && h >= 2)
                    .unwrap_or((3, 2));
                effects.push_start_effect(SideStartEffect::BuffDistinctTribes {
                    attack: atk,
                    health: hp,
                });
            }
            EMERALD_DREAMCATCHER => {
                effects.push_start_effect(SideStartEffect::SetDragonsAttackToHighest);
            }
            ETERNAL_PORTRAIT_LESSER => {
                effects.push_start_effect(SideStartEffect::GiveEternalKnightsTauntAndReborn);
            }
            FISHY_STICKER => effects.push_start_effect(SideStartEffect::SummonGoldenFish),
            HERALD_STICKER => {
                effects.push_start_effect(SideStartEffect::TriggerAllFriendlyDeathrattles);
            }
            HOGGY_BANK => {
                effects.push_start_effect(SideStartEffect::GrantDeathrattle {
                    tribe: Some(Tribe::Quilboar),
                    limit: None,
                    kind: GrantedDeathrattleKind::NoOp,
                });
            }
            HOGWASH_BASIN => {
                effects.push_start_effect(SideStartEffect::PlayBloodGemsAll { count: nz(3) });
            }
            HOLY_MALLET => {
                effects.push_start_effect(SideStartEffect::GiveEdgesKeyword {
                    tribe: None,
                    keyword: Keyword::DivineShield,
                });
            }
            IRONFORGE_ANVIL => effects.push_start_effect(SideStartEffect::TripleNoTypeStats),
            JARRED_FROSTLING => {
                effects.push_start_effect(SideStartEffect::GrantDeathrattle {
                    tribe: Some(Tribe::Elemental),
                    limit: Some(nz(3)),
                    kind: GrantedDeathrattleKind::FlourishingFrostling,
                });
            }
            KARAZHAN_CHESS_SET => effects.push_start_effect(SideStartEffect::CopyLeftmost),
            LIGHTFEATHER_STICKER => {
                effects.push_start_effect(SideStartEffect::GiveRallyMinionsShield);
            }
            MYRMIDON_STICKER => {
                effects.push_start_effect(SideStartEffect::DoubleEdgesTribeStats {
                    tribe: Tribe::Naga,
                });
            }
            POWDER_KEG => {
                effects.push_start_effect(SideStartEffect::GrantDeathrattle {
                    tribe: Some(Tribe::Pirate),
                    limit: Some(nz(3)),
                    kind: GrantedDeathrattleKind::SkyPirateFromOwnAttack,
                });
            }
            PROTECTIVE_RING => {
                effects.push_start_effect(SideStartEffect::GiveRandomTribeKeyword {
                    tribe: Tribe::Pirate,
                    keyword: Keyword::DivineShield,
                    count: nz(4),
                });
            }
            RIVENDARE_PORTRAIT => {
                effects.push_start_effect(SideStartEffect::DoubleRivendareHealth);
            }
            RUSTY_TRIDENT => {
                effects.push_start_effect(SideStartEffect::GrantDeathrattle {
                    tribe: Some(Tribe::Naga),
                    limit: None,
                    kind: GrantedDeathrattleKind::NoOp,
                });
            }
            RYLAK_PORTRAIT => {
                effects.push_start_effect(SideStartEffect::TriggerRylakDeathrattles);
            }
            SHIP_IN_A_BOTTLE => effects.push_start_effect(SideStartEffect::ShipInABottle),
            SKY_GOLEM_PORTRAIT => {
                effects.push_start_effect(SideStartEffect::GrantDeathrattle {
                    tribe: None,
                    limit: None,
                    kind: GrantedDeathrattleKind::BuffWarbandPermanent {
                        attack: 3,
                        health: 3,
                    },
                });
            }
            SOUL_FERMENTER => effects.push_start_effect(SideStartEffect::SoulFermenter),
            STEGODON_PORTRAIT => {
                effects.push_start_effect(SideStartEffect::GiveLeftmostTribeShield {
                    tribe: Tribe::Beast,
                    count: nz(2),
                });
            }
            SUMMONING_SPHERE => {
                effects.push_start_effect(SideStartEffect::SummonTeammateHighestHealth);
            }
            TINYFIN_ONESIE => {
                effects.push_start_effect(SideStartEffect::LeftmostGainHighestHandStats);
            }
            TRAINING_CERTIFICATE => {
                effects
                    .push_start_effect(SideStartEffect::DoubleLowestAttackStats { count: nz(2) });
            }
            VALOROUS_MEDALLION_LESSER => {
                effects.push_start_effect(SideStartEffect::BuffWarband {
                    attack: 2,
                    health: 2,
                });
            }
            VALOROUS_MEDALLION_GREATER => {
                effects.push_start_effect(SideStartEffect::BuffWarband {
                    attack: 6,
                    health: 6,
                });
            }
            VASHJIR_ANEMONE => {
                let hp = u16::try_from(spells_steps)
                    .unwrap_or(u16::MAX)
                    .saturating_add(1);
                effects.push_start_effect(SideStartEffect::BuffTribe {
                    tribe: Tribe::Naga,
                    attack: 0,
                    health: hp,
                });
            }
            YULON_STICKER => {
                effects.push_start_effect(SideStartEffect::MakeHighestTierTribeGolden {
                    tribe: Tribe::Dragon,
                });
            }
            _ => {}
        }
    }
}
