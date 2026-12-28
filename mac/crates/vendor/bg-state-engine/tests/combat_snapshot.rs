use bg_state_engine::Tracker;

/// Real card IDs: Water Invocation hero power, Deathly Phylactery trinket, a stale proxy
/// hero power from an older opponent, and Toreth's Blessing on the opponent's minion.
const LOG: &str = "CREATE_GAME
GameEntity EntityID=1
tag=BACON_COMBAT_DAMAGE_CAP_ENABLED value=0
Player EntityID=2 PlayerID=1
tag=HERO_ENTITY value=10
tag=BACON_BLOODGEMBUFFATKVALUE value=3
Player EntityID=3 PlayerID=9
game:GameType=GT_BATTLEGROUNDS
game:PlayerID=1, PlayerName=Local Fixture Player
FULL_ENTITY - Creating ID=10 CardID=BG22_HERO_001
tag=CARDTYPE value=HERO
tag=CONTROLLER value=1
tag=ZONE value=PLAY
tag=PLAYER_TECH_LEVEL value=4
tag=HEALTH value=30
FULL_ENTITY - Creating ID=12 CardID=BG22_HERO_001p_t3
tag=CARDTYPE value=HERO_POWER
tag=CONTROLLER value=1
tag=ZONE value=PLAY
tag=CREATOR value=10
tag=TAG_SCRIPT_DATA_NUM_1 value=2
FULL_ENTITY - Creating ID=13 CardID=BG30_MagicItem_700
tag=CARDTYPE value=BATTLEGROUND_TRINKET
tag=CONTROLLER value=1
tag=ZONE value=PLAY
FULL_ENTITY - Creating ID=14 CardID=BG25_011pe
tag=CARDTYPE value=ENCHANTMENT
tag=CONTROLLER value=1
tag=ZONE value=PLAY
tag=ATTACHED value=2
tag=TAG_SCRIPT_DATA_NUM_1 value=5
FULL_ENTITY - Creating ID=30 CardID=BG25_010
tag=CARDTYPE value=MINION
tag=CONTROLLER value=1
tag=ZONE value=PLAY
tag=ZONE_POSITION value=1
tag=ATK value=7
tag=HEALTH value=4
tag=TECH_LEVEL value=4
FULL_ENTITY - Creating ID=40 CardID=TB_BaconShop_HERO_PH
tag=CARDTYPE value=HERO
tag=CONTROLLER value=9
tag=ZONE value=PLAY
tag=BACON_COMBAT_PHASE_HERO value=1
FULL_ENTITY - Creating ID=41 CardID=TB_BaconShop_HP_040
tag=CARDTYPE value=HERO_POWER
tag=CONTROLLER value=9
tag=ZONE value=PLAY
tag=CREATOR value=40
TAG_CHANGE Entity=GameEntity tag=TURN value=1
TAG_CHANGE Entity=GameEntity tag=TURN value=2
FULL_ENTITY - Creating ID=11 CardID=BG31_HERO_005
tag=CARDTYPE value=HERO
tag=CONTROLLER value=9
tag=ZONE value=PLAY
tag=PLAYER_TECH_LEVEL value=3
tag=HEALTH value=30
tag=BACON_COMBAT_PHASE_HERO value=1
FULL_ENTITY - Creating ID=15 CardID=BG31_HERO_005p
tag=CARDTYPE value=HERO_POWER
tag=CONTROLLER value=9
tag=ZONE value=PLAY
tag=CREATOR value=11
FULL_ENTITY - Creating ID=31 CardID=BG36_515
tag=CARDTYPE value=MINION
tag=CONTROLLER value=9
tag=ZONE value=PLAY
tag=ZONE_POSITION value=1
tag=ATK value=2
tag=HEALTH value=3
tag=TECH_LEVEL value=2
tag=DIVINE_SHIELD value=1
FULL_ENTITY - Creating ID=32 CardID=BG36_MidGameEffect_000t15e
tag=CARDTYPE value=ENCHANTMENT
tag=CONTROLLER value=9
tag=ZONE value=PLAY
tag=ATTACHED value=31
FULL_ENTITY - Creating ID=33 CardID=BG36_515e
tag=CARDTYPE value=ENCHANTMENT
tag=CONTROLLER value=9
tag=ZONE value=GRAVEYARD
tag=ATTACHED value=31
BLOCK_START BlockType=ATTACK Entity=30 EffectCardId= Target=31 SubOption=-1
BLOCK_END";

fn ingest(tracker: &mut Tracker, lines: &str) {
    for line in lines.lines() {
        let (method, line) = match line.split_once(':') {
            Some(("game", value)) => ("DebugPrintGame", value),
            _ => ("DebugPrintPower", line),
        };
        tracker.ingest(format!("D 10:01:01.000000 GameState.{method}() - {line}").as_bytes());
    }
}

#[test]
fn first_attack_records_the_enclosing_wingmen_trigger() {
    let mut tracker = Tracker::default();
    let log = LOG.replace(
        "BLOCK_START BlockType=ATTACK Entity=30",
        "FULL_ENTITY - Creating ID=42 CardID=TB_BaconShop_HP_069\ntag=CARDTYPE value=HERO_POWER\ntag=ZONE value=SETASIDE\nBLOCK_START BlockType=TRIGGER Entity=42 EffectCardId= Target=0 SubOption=-1\nBLOCK_START BlockType=ATTACK Entity=30",
    );
    ingest(&mut tracker, &log);
    let setup = tracker.fights()[0].setup;
    assert_eq!(setup.first_attack_wingmen_source, Some(42));
    assert!(setup.first_attacker_is_immediate);
}

#[test]
fn first_attack_captures_every_side_entity_with_its_tags_and_enchantments() {
    let mut tracker = Tracker::default();
    ingest(&mut tracker, LOG);
    let fight = &tracker.fights()[0];
    let snapshot = fight.snapshot.as_deref().expect("combat snapshot");

    let friendly = &snapshot.friendly;
    assert_eq!(
        friendly.hero.as_ref().unwrap().card_id.as_deref(),
        Some("BG22_HERO_001")
    );
    assert_eq!(friendly.hero_powers.len(), 1);
    let power = &friendly.hero_powers[0];
    assert_eq!(power.card_id.as_deref(), Some("BG22_HERO_001p_t3"));
    assert_eq!(power.tag("TAG_SCRIPT_DATA_NUM_1"), Some("2"));
    assert_eq!(
        friendly.trinkets[0].card_id.as_deref(),
        Some("BG30_MagicItem_700")
    );
    let player = friendly.player.as_ref().unwrap();
    assert_eq!(player.tag("BACON_BLOODGEMBUFFATKVALUE"), Some("3"));
    assert_eq!(
        player.enchantments[0].card_id.as_deref(),
        Some("BG25_011pe")
    );
    assert_eq!(
        player.enchantments[0].tag_i64("TAG_SCRIPT_DATA_NUM_1"),
        Some(5)
    );
    assert_eq!(friendly.minions[0].tag("ATK"), Some("7"));

    let opposing = &snapshot.opposing;
    assert_eq!(
        opposing.hero.as_ref().unwrap().card_id.as_deref(),
        Some("BG31_HERO_005")
    );
    // The older proxy's power stays out; the current opponent's power is kept.
    let powers: Vec<_> = opposing
        .hero_powers
        .iter()
        .filter_map(|p| p.card_id.as_deref())
        .collect();
    assert_eq!(powers, ["BG31_HERO_005p"]);
    let minion = &opposing.minions[0];
    assert_eq!(minion.tag("DIVINE_SHIELD"), Some("1"));
    // Only the enchantment still in play is attached.
    let enchantments: Vec<_> = minion
        .enchantments
        .iter()
        .filter_map(|e| e.card_id.as_deref())
        .collect();
    assert_eq!(enchantments, ["BG36_MidGameEffect_000t15e"]);
    assert!(opposing.logged_entities.is_empty());
    assert!(
        !minion.enchantments.iter().any(|e| e.entity_id == 33)
            && !opposing.other.iter().any(|e| e.entity_id == 33),
        "inactive GRAVEYARD enchantment 33 must not be retained in combat snapshot"
    );
}

#[test]
fn preserves_uncontrolled_anomalies_and_unattached_active_enchantments() {
    let log = LOG.replacen(
        "BLOCK_START BlockType=ATTACK",
        "FULL_ENTITY - Creating ID=90 CardID=DEMO_ANOMALY
tag=CARDTYPE value=BATTLEGROUND_ANOMALY
tag=ZONE value=PLAY
tag=TAG_SCRIPT_DATA_NUM_1 value=4
FULL_ENTITY - Creating ID=91 CardID=DEMO_ENCHANTMENT
tag=CARDTYPE value=ENCHANTMENT
tag=CONTROLLER value=9
tag=ZONE value=PLAY
FULL_ENTITY - Creating ID=92 CardID=DEMO_UNASSIGNED_ENCHANTMENT
tag=CARDTYPE value=ENCHANTMENT
tag=ZONE value=PLAY
FULL_ENTITY - Creating ID=94 CardID=DEMO_NESTED_ENCHANTMENT
tag=CARDTYPE value=ENCHANTMENT
tag=CONTROLLER value=9
tag=ZONE value=PLAY
tag=ATTACHED value=32
FULL_ENTITY - Creating ID=95 CardID=DEMO_SECRET
tag=CARDTYPE value=SPELL
tag=CONTROLLER value=9
tag=ZONE value=HAND
HIDE_ENTITY - Entity=95 tag=ZONE value=SECRET
BLOCK_START BlockType=ATTACK",
        1,
    );
    let mut tracker = Tracker::default();
    ingest(&mut tracker, &log);
    let snapshot = tracker.fights()[0].snapshot.as_ref().unwrap();
    assert_eq!(snapshot.unassigned_effects[0].entity_id, 92);
    let secret = snapshot
        .opposing
        .other
        .iter()
        .find(|entity| entity.entity_id == 95)
        .unwrap();
    assert_eq!(secret.zone.as_deref(), Some("SECRET"));
    assert_eq!(secret.card_id, None);
    let nested = &snapshot.opposing.minions[0].enchantments[1];
    assert_eq!(nested.entity_id, 94);
    assert_eq!(nested.tag_i64("ATTACHED"), Some(32));
    assert!(
        !snapshot
            .opposing
            .other
            .iter()
            .any(|entity| entity.entity_id == 94)
    );
    assert_eq!(
        snapshot.anomalies[0].tag_i64("TAG_SCRIPT_DATA_NUM_1"),
        Some(4)
    );
    assert!(
        snapshot
            .opposing
            .other
            .iter()
            .any(|entity| entity.entity_id == 91)
    );
}

/// Bob builds the opponent board after `STEP=MAIN_START`, Water Invocation then shields the
/// friendly minion, and the fight ends without a hero attack.
const START_LOG: &str = "CREATE_GAME
GameEntity EntityID=1
Player EntityID=2 PlayerID=1
tag=HERO_ENTITY value=10
Player EntityID=3 PlayerID=9
game:GameType=GT_BATTLEGROUNDS
game:PlayerID=1, PlayerName=Local Fixture Player
FULL_ENTITY - Creating ID=10 CardID=BG22_HERO_001
tag=CARDTYPE value=HERO
tag=CONTROLLER value=1
tag=ZONE value=PLAY
tag=HEALTH value=30
FULL_ENTITY - Creating ID=12 CardID=BG22_HERO_001p_t3
tag=CARDTYPE value=HERO_POWER
tag=CONTROLLER value=1
tag=ZONE value=PLAY
tag=CREATOR value=10
FULL_ENTITY - Creating ID=45 CardID=TB_BaconShopBob_SKIN_AO
tag=CARDTYPE value=HERO
tag=CONTROLLER value=9
tag=ZONE value=PLAY
FULL_ENTITY - Creating ID=30 CardID=BG25_010
tag=CARDTYPE value=MINION
tag=CONTROLLER value=1
tag=ZONE value=PLAY
tag=ZONE_POSITION value=1
tag=ATK value=3
tag=HEALTH value=3
TAG_CHANGE Entity=GameEntity tag=TURN value=1
TAG_CHANGE Entity=GameEntity tag=TURN value=2
TAG_CHANGE Entity=GameEntity tag=STEP value=MAIN_START
BLOCK_START BlockType=TRIGGER Entity=45 EffectCardId= EffectIndex=0 Target=0 SubOption=-1 TriggerKeyword=TAG_NOT_SET
FULL_ENTITY - Creating ID=11 CardID=BG31_HERO_005
tag=CARDTYPE value=HERO
tag=CONTROLLER value=9
tag=ZONE value=PLAY
tag=HEALTH value=30
tag=BACON_COMBAT_PHASE_HERO value=1
FULL_ENTITY - Creating ID=31 CardID=BG36_515
tag=CARDTYPE value=MINION
tag=CONTROLLER value=9
tag=ZONE value=PLAY
tag=ZONE_POSITION value=1
tag=ATK value=3
tag=HEALTH value=3
BLOCK_END
BLOCK_START BlockType=TRIGGER Entity=12 EffectCardId= EffectIndex=0 Target=0 SubOption=-1 TriggerKeyword=TAG_NOT_SET
TAG_CHANGE Entity=30 tag=DIVINE_SHIELD value=1
BLOCK_END
BLOCK_START BlockType=ATTACK Entity=30 EffectCardId= Target=31 SubOption=-1
BLOCK_END
TAG_CHANGE Entity=GameEntity tag=TURN value=3";

#[test]
fn start_of_combat_state_is_kept_and_a_fight_without_hero_attack_is_a_tie() {
    let mut tracker = Tracker::default();
    ingest(&mut tracker, START_LOG);
    let fight = &tracker.fights()[0];
    let start = fight
        .start
        .as_deref()
        .expect("state before Start of Combat");
    let ids = |board: &[bg_state_engine::Minion]| -> Vec<_> {
        board.iter().filter_map(|m| m.card_id.clone()).collect()
    };
    // Bob's setup block ran before the capture; Water Invocation ran after it.
    assert_eq!(ids(&start.opposing), ["BG36_515"]);
    assert!(
        !start.friendly[0]
            .keywords
            .iter()
            .any(|k| k == "DIVINE_SHIELD")
    );
    assert!(
        fight.friendly[0]
            .keywords
            .iter()
            .any(|k| k == "DIVINE_SHIELD")
    );
    assert!(start.snapshot.is_some());
    assert_eq!(start.setup.first_attacker, None);
    assert_eq!(fight.observed_damage, Some(0));
}

#[test]
fn unconfirmed_hero_attack_as_first_attack_does_not_become_a_tie() {
    let log = START_LOG.replace(
        "BlockType=ATTACK Entity=30 EffectCardId= Target=31",
        "BlockType=ATTACK Entity=10 EffectCardId= Target=0",
    );
    let mut tracker = Tracker::default();
    ingest(&mut tracker, &log);
    assert_eq!(tracker.fights().len(), 1);
    assert_eq!(tracker.fights()[0].observed_damage, None);
}

#[test]
fn immediate_start_of_combat_triggers_mark_first_attacker_and_keep_removed_target() {
    // Test 1: Local Lock and Load (BG22_HERO_000p_Alt) with TAG_SCRIPT_DATA_ENT_1 pointing
    // at a removed Tavern minion (CONTROLLER=9), summoning at SoC and attacking with Target=0.
    let lock_and_load = "CREATE_GAME
GameEntity EntityID=1
Player EntityID=2 PlayerID=1
tag=HERO_ENTITY value=10
Player EntityID=3 PlayerID=9
game:GameType=GT_BATTLEGROUNDS
game:PlayerID=1, PlayerName=Local Fixture Player
FULL_ENTITY - Creating ID=10 CardID=BG22_HERO_000
tag=CARDTYPE value=HERO
tag=CONTROLLER value=1
tag=ZONE value=PLAY
tag=HEALTH value=30
FULL_ENTITY - Creating ID=900 CardID=BG36_116
tag=CARDTYPE value=MINION
tag=CONTROLLER value=9
tag=ZONE value=SETASIDE
tag=ATK value=5
tag=HEALTH value=7
FULL_ENTITY - Creating ID=13 CardID=BG22_HERO_000p_Alt
tag=CARDTYPE value=HERO_POWER
tag=CONTROLLER value=1
tag=ZONE value=PLAY
tag=CREATOR value=10
tag=TAG_SCRIPT_DATA_NUM_1 value=1
tag=TAG_SCRIPT_DATA_ENT_1 value=900
FULL_ENTITY - Creating ID=11 CardID=BG31_HERO_005
tag=CARDTYPE value=HERO
tag=CONTROLLER value=9
tag=ZONE value=PLAY
tag=HEALTH value=30
tag=BACON_COMBAT_PHASE_HERO value=1
FULL_ENTITY - Creating ID=31 CardID=BG36_515
tag=CARDTYPE value=MINION
tag=CONTROLLER value=9
tag=ZONE value=PLAY
tag=ZONE_POSITION value=1
tag=ATK value=3
tag=HEALTH value=3
TAG_CHANGE Entity=GameEntity tag=TURN value=1
TAG_CHANGE Entity=GameEntity tag=TURN value=2
TAG_CHANGE Entity=11 tag=BACON_COMBAT_PHASE_HERO value=1
TAG_CHANGE Entity=GameEntity tag=STEP value=MAIN_START
BLOCK_START BlockType=TRIGGER Entity=13 EffectCardId= EffectIndex=0 Target=0 SubOption=-1 TriggerKeyword=TAG_NOT_SET
FULL_ENTITY - Creating ID=50 CardID=BG36_116
tag=CARDTYPE value=MINION
tag=CONTROLLER value=1
tag=ZONE value=PLAY
tag=ZONE_POSITION value=1
tag=ATK value=5
tag=HEALTH value=7
tag=COPIED_FROM_ENTITY_ID value=900
BLOCK_START BlockType=ATTACK Entity=50 EffectCardId= Target=0 SubOption=-1
BLOCK_END
BLOCK_END
TAG_CHANGE Entity=GameEntity tag=TURN value=3";

    let mut tracker = Tracker::default();
    ingest(&mut tracker, lock_and_load);
    let fight = &tracker.fights()[0];
    assert!(fight.setup.first_attacker_is_immediate);
    assert_eq!(fight.setup.first_attack_wingmen_source, None);
    assert_eq!(
        fight.setup.first_attacker,
        Some(bg_state_engine::CombatSide::Friendly)
    );
    let start_friendly = &fight
        .start
        .as_ref()
        .unwrap()
        .snapshot
        .as_ref()
        .unwrap()
        .friendly;
    let lock = &start_friendly.hero_powers[0];
    assert_eq!(lock.script_entity(1), Some(900));
    let preserved = start_friendly.entity_by_id(900).unwrap();
    assert_eq!(preserved.card_id.as_deref(), Some("BG36_116"));
    let copy_spawned = &fight.snapshot.as_ref().unwrap().friendly.minions[0];
    assert_eq!(copy_spawned.copied_from_entity_id(), Some(900));

    // Test 2: Heroic Broodmother (BG36_849) SoC TRIGGER + self ATTACK.
    let broodmother = START_LOG
        .replace(
            "FULL_ENTITY - Creating ID=30 CardID=BG25_010",
            "FULL_ENTITY - Creating ID=30 CardID=BG36_849",
        )
        .replace(
            "BLOCK_START BlockType=TRIGGER Entity=12 EffectCardId= EffectIndex=0 Target=0 SubOption=-1 TriggerKeyword=TAG_NOT_SET
TAG_CHANGE Entity=30 tag=DIVINE_SHIELD value=1
BLOCK_END
BLOCK_START BlockType=ATTACK Entity=30 EffectCardId= Target=31 SubOption=-1
BLOCK_END",
            "BLOCK_START BlockType=TRIGGER Entity=30 EffectCardId= EffectIndex=0 Target=0 SubOption=-1 TriggerKeyword=TRIGGER_VISUAL
BLOCK_START BlockType=ATTACK Entity=30 EffectCardId= Target=0 SubOption=-1
BLOCK_END
BLOCK_END",
        );
    let mut tracker = Tracker::default();
    ingest(&mut tracker, &broodmother);
    let fight = &tracker.fights()[0];
    assert!(fight.setup.first_attacker_is_immediate);
    assert_eq!(fight.setup.first_attack_wingmen_source, None);
    assert_eq!(
        fight.setup.first_attacker,
        Some(bg_state_engine::CombatSide::Friendly)
    );
    assert_eq!(fight.setup.first_attacker_position, Some(1));

    // Test 3: Golden Scallywag (TB_BaconUps_141) SoC-killed immediate Pirate token attack.
    let golden_scallywag = START_LOG
        .replace(
            "FULL_ENTITY - Creating ID=30 CardID=BG25_010",
            "FULL_ENTITY - Creating ID=30 CardID=TB_BaconUps_141",
        )
        .replace(
            "BLOCK_START BlockType=TRIGGER Entity=12 EffectCardId= EffectIndex=0 Target=0 SubOption=-1 TriggerKeyword=TAG_NOT_SET
TAG_CHANGE Entity=30 tag=DIVINE_SHIELD value=1
BLOCK_END
BLOCK_START BlockType=ATTACK Entity=30 EffectCardId= Target=31 SubOption=-1
BLOCK_END",
            "BLOCK_START BlockType=TRIGGER Entity=30 EffectCardId= EffectIndex=0 Target=0 SubOption=-1 TriggerKeyword=DEATHRATTLE
FULL_ENTITY - Creating ID=60 CardID=BGS_061t
tag=CARDTYPE value=MINION
tag=CONTROLLER value=1
tag=ZONE value=PLAY
tag=ZONE_POSITION value=2
tag=ATK value=2
tag=HEALTH value=2
BLOCK_START BlockType=ATTACK Entity=60 EffectCardId= Target=0 SubOption=-1
BLOCK_END
BLOCK_END",
        );
    let mut tracker = Tracker::default();
    ingest(&mut tracker, &golden_scallywag);
    let fight = &tracker.fights()[0];
    assert!(fight.setup.first_attacker_is_immediate);
    assert_eq!(fight.setup.first_attack_wingmen_source, None);
    assert_eq!(fight.setup.first_attacker_position, Some(2));
}

#[test]
fn duos_start_of_combat_attaches_teammate_first_wave_without_leaking_to_wave_2() {
    let log = "CREATE_GAME
GameEntity EntityID=1
Player EntityID=2 PlayerID=1
tag=TEAM_ID value=2
tag=HERO_ENTITY value=10
Player EntityID=3 PlayerID=2
tag=TEAM_ID value=2
tag=HERO_ENTITY value=11
Player EntityID=4 PlayerID=3
tag=TEAM_ID value=5
tag=HERO_ENTITY value=12
Player EntityID=5 PlayerID=4
tag=TEAM_ID value=5
tag=HERO_ENTITY value=13
game:GameType=GT_BATTLEGROUNDS_DUO
game:PlayerID=1, PlayerName=Local#1
FULL_ENTITY - Creating ID=10 CardID=BG_HERO_LOCAL
tag=CARDTYPE value=HERO
tag=CONTROLLER value=1
tag=ZONE value=PLAY
FULL_ENTITY - Creating ID=11 CardID=BG22_HERO_001
tag=CARDTYPE value=HERO
tag=CONTROLLER value=2
tag=ZONE value=PLAY
FULL_ENTITY - Creating ID=14 CardID=BG22_HERO_001p_t3
tag=CARDTYPE value=HERO_POWER
tag=CONTROLLER value=2
tag=ZONE value=PLAY
tag=CREATOR value=11
FULL_ENTITY - Creating ID=12 CardID=BG_HERO_ENEMY_1
tag=CARDTYPE value=HERO
tag=CONTROLLER value=3
tag=ZONE value=PLAY
FULL_ENTITY - Creating ID=13 CardID=BG_HERO_ENEMY_2
tag=CARDTYPE value=HERO
tag=CONTROLLER value=4
tag=ZONE value=PLAY
FULL_ENTITY - Creating ID=45 CardID=TB_BaconShopBob_SKIN_AO
tag=CARDTYPE value=HERO
tag=CONTROLLER value=9
tag=ZONE value=PLAY
FULL_ENTITY - Creating ID=302 CardID=BG25_010
tag=CARDTYPE value=MINION
tag=CONTROLLER value=1
tag=ZONE value=PLAY
tag=ZONE_POSITION value=1
tag=ATK value=4
tag=HEALTH value=4
FULL_ENTITY - Creating ID=301 CardID=BG25_010
tag=CARDTYPE value=MINION
tag=CONTROLLER value=2
tag=ZONE value=PLAY
tag=ZONE_POSITION value=1
tag=ATK value=6
tag=HEALTH value=6
TAG_CHANGE Entity=GameEntity tag=TURN value=1
TAG_CHANGE Entity=GameEntity tag=TURN value=2
TAG_CHANGE Entity=12 tag=BACON_COMBAT_PHASE_HERO value=1
TAG_CHANGE Entity=GameEntity tag=STEP value=MAIN_START
BLOCK_START BlockType=TRIGGER Entity=45 EffectCardId= EffectIndex=0 Target=0 SubOption=-1 TriggerKeyword=TAG_NOT_SET
FULL_ENTITY - Creating ID=401 CardID=BG_ENEMY_1_MINION
tag=CARDTYPE value=MINION
tag=CONTROLLER value=3
tag=ZONE value=PLAY
tag=ZONE_POSITION value=1
tag=ATK value=5
tag=HEALTH value=5
FULL_ENTITY - Creating ID=402 CardID=BG_ENEMY_2_MINION
tag=CARDTYPE value=MINION
tag=CONTROLLER value=4
tag=ZONE value=PLAY
tag=ZONE_POSITION value=1
tag=ATK value=7
tag=HEALTH value=7
BLOCK_END
BLOCK_START BlockType=TRIGGER Entity=14 EffectCardId= EffectIndex=0 Target=0 SubOption=-1 TriggerKeyword=TAG_NOT_SET
TAG_CHANGE Entity=301 tag=DIVINE_SHIELD value=1
BLOCK_END
BLOCK_START BlockType=ATTACK Entity=301 EffectCardId= Target=401 SubOption=-1
BLOCK_END
BLOCK_START BlockType=ATTACK Entity=302 EffectCardId= Target=402 SubOption=-1
BLOCK_END
TAG_CHANGE Entity=GameEntity tag=TURN value=3";

    let mut tracker = Tracker::default();
    ingest(&mut tracker, log);
    let waves = tracker.duos_fights_for_round(1);
    assert_eq!(waves.len(), 2);

    assert_eq!(waves[0].friendly_seat, 2);
    assert_eq!(waves[0].opposing_seat, 3);
    assert!(waves[0].friendly_is_teammate);
    let wave1_start = waves[0]
        .combat
        .start
        .as_deref()
        .expect("teammate-first Wave 1 keeps Combat.start");
    assert_eq!(wave1_start.friendly[0].entity_id, 301);
    assert!(
        !wave1_start.friendly[0]
            .keywords
            .iter()
            .any(|k| k == "DIVINE_SHIELD")
    );
    assert_eq!(wave1_start.snapshot.as_ref().unwrap().friendly.seat, 2);
    assert_eq!(wave1_start.snapshot.as_ref().unwrap().opposing.seat, 3);
    assert!(
        waves[0].combat.friendly[0]
            .keywords
            .iter()
            .any(|k| k == "DIVINE_SHIELD")
    );

    assert_eq!(waves[1].friendly_seat, 1);
    assert_eq!(waves[1].opposing_seat, 4);
    assert!(!waves[1].friendly_is_teammate);
    assert!(
        waves[1].combat.start.is_none(),
        "Wave 1 start must not leak onto Wave 2"
    );
}

#[test]
fn capture_start_ignores_unrevealed_placeholders_and_survives_block_depth_drift() {
    // Leak unclosed Recruit blocks so block_depth is non-zero before combat begins,
    // emit a blank server placeholder TRIGGER after Bob's setup block, then verify
    // Combat.start is captured at Water Invocation (before DIVINE_SHIELD) and the
    // first non-zero Target attack still captures despite drifted block_depth.
    let log = START_LOG
        .replace(
            "TAG_CHANGE Entity=GameEntity tag=TURN value=2",
            "BLOCK_START BlockType=PLAY Entity=30 EffectCardId= Target=0 SubOption=-1
BLOCK_START BlockType=ATTACK Entity=30 EffectCardId= Target=0 SubOption=-1
TAG_CHANGE Entity=GameEntity tag=TURN value=2",
        )
        .replace(
            "BLOCK_START BlockType=TRIGGER Entity=12",
            "FULL_ENTITY - Creating ID=575 CardID=
BLOCK_START BlockType=TRIGGER Entity=575 EffectCardId= EffectIndex=-1 Target=0 SubOption=-1 TriggerKeyword=TAG_NOT_SET
BLOCK_END
BLOCK_START BlockType=TRIGGER Entity=12",
        );
    let mut tracker = Tracker::default();
    ingest(&mut tracker, &log);
    let fight = &tracker.fights()[0];
    let start = fight
        .start
        .as_deref()
        .expect("start captured despite drifted depth and blank placeholder");
    assert_eq!(start.opposing[0].card_id.as_deref(), Some("BG36_515"));
    assert!(
        !start.friendly[0]
            .keywords
            .iter()
            .any(|k| k == "DIVINE_SHIELD")
    );
    assert!(
        fight.friendly[0]
            .keywords
            .iter()
            .any(|k| k == "DIVINE_SHIELD")
    );
    assert_eq!(
        fight.setup.first_attacker,
        Some(bg_state_engine::CombatSide::Friendly)
    );
    assert!(!fight.setup.first_attacker_is_immediate);
}
