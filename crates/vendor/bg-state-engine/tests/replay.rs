use bg_state_engine::{ActionKind, CombatSide, DamageCap, Phase, Tracker};

const SAMPLE: &str = "CREATE_GAME
GameEntity EntityID=19
tag=BACON_COMBAT_DAMAGE_CAP value=5
tag=BACON_COMBAT_DAMAGE_CAP_ENABLED value=1
Player EntityID=20 PlayerID=7
tag=HERO_ENTITY value=89
Player EntityID=21 PlayerID=15
game:GameType=GT_BATTLEGROUNDS
game:PlayerID=7, PlayerName=Fixture Player#123
game:PlayerID=15, PlayerName=Fixture Tavern
FULL_ENTITY - Creating ID=89 CardID=BG_HERO_LOCAL
tag=CARDTYPE value=HERO
tag=ZONE value=PLAY
tag=CONTROLLER value=7
tag=PLAYER_TECH_LEVEL value=3
tag=HEALTH value=30
tag=DAMAGE value=2
tag=ARMOR value=6
TAG_CHANGE Entity=GameEntity tag=STEP value=BEGIN_MULLIGAN
TAG_CHANGE Entity=GameEntity tag=TURN value=1
TAG_CHANGE Entity=Fixture Player#123 tag=NEXT_OPPONENT_PLAYER_ID value=3
FULL_ENTITY - Creating ID=100 CardID=BG_HERO_RIVAL
tag=CARDTYPE value=HERO
tag=PLAYER_TECH_LEVEL value=2
tag=PLAYER_LEADERBOARD_PLACE value=2
TAG_CHANGE Entity=100 tag=PLAYER_TRIPLES value=1
options:id=42
options:option 1 type=POWER mainEntity=[entityName=Buy id=40 zone=PLAY zonePos=0 cardId=TB_BaconShop_DragBuy player=7] error=NONE
options:target 0 entity=[entityName=Shop id=8 zone=PLAY zonePos=1 cardId=BG_FIXTURE player=15] error=NONE
submit:selectedOption=1 selectedSubOption=-1 selectedTarget=8 selectedPosition=0
FULL_ENTITY - Creating ID=200 CardID=BG_FRIEND
tag=CARDTYPE value=MINION
tag=CONTROLLER value=7
tag=ZONE value=PLAY
tag=ZONE_POSITION value=1
tag=ATK value=4
tag=HEALTH value=6
tag=DIVINE_SHIELD value=1
TAG_CHANGE Entity=GameEntity tag=TURN value=2
FULL_ENTITY - Creating ID=201 CardID=BG_HERO_RIVAL
tag=CARDTYPE value=HERO
tag=CONTROLLER value=15
tag=ZONE value=PLAY
tag=PLAYER_LEADERBOARD_PLACE value=2
tag=PLAYER_TECH_LEVEL value=2
tag=HEALTH value=30
tag=ARMOR value=3
TAG_CHANGE Entity=201 tag=BACON_COMBAT_PHASE_HERO value=1
TAG_CHANGE Entity=Fixture Tavern tag=BACON_CURRENT_COMBAT_PLAYER_ID value=3
FULL_ENTITY - Creating ID=301 CardID=BG_RIVAL_MINION
tag=CARDTYPE value=MINION
tag=CONTROLLER value=15
tag=ZONE value=PLAY
tag=ZONE_POSITION value=1
tag=ATK value=3
tag=HEALTH value=3
tag=TECH_LEVEL value=2
BLOCK_START BlockType=ATTACK Entity=200 EffectCardId= Target=301 SubOption=-1
TAG_CHANGE Entity=201 tag=DAMAGE value=1
BLOCK_END
BLOCK_START BlockType=ATTACK Entity=301 EffectCardId= Target=200 SubOption=-1
BLOCK_END";

fn ingest(tracker: &mut Tracker, lines: &str) {
    for line in lines.lines() {
        let (method, line) = match line.split_once(':') {
            Some(("game", value)) => ("DebugPrintGame", value),
            Some(("options", value)) => ("DebugPrintOptions", value),
            Some(("submit", value)) => ("SendOption", value),
            _ => ("DebugPrintPower", line),
        };
        tracker.ingest(format!("D 10:01:01.000000 GameState.{method}() - {line}").as_bytes());
    }
}

#[test]
fn snapshots_the_first_observed_attack_with_lobby_identity_and_local_actions() {
    let mut tracker = Tracker::default();
    ingest(&mut tracker, SAMPLE);
    let snapshot = tracker.snapshot().unwrap();
    assert_eq!(snapshot.phase, Phase::Combat);
    assert_eq!(snapshot.lobby_heroes.len(), 1);
    assert_eq!(snapshot.actions[0].kind, ActionKind::Buy);
    assert_eq!(snapshot.actions[0].card_id.as_deref(), Some("BG_FIXTURE"));
    assert_eq!(snapshot.triples[0].tavern_tier, Some(2));
    assert_eq!(snapshot.fights.len(), 1);
    let combat = &snapshot.fights[0];
    assert_eq!(combat.expected_opponent_seat, Some(3));
    assert_eq!(combat.observed_opponent_seat, Some(3));
    assert_eq!(
        combat.observed_opponent_hero.as_deref(),
        Some("BG_HERO_RIVAL")
    );
    assert_eq!(combat.friendly[0].keywords, ["DIVINE_SHIELD"]);
    assert_eq!(combat.opposing[0].attack, Some(3));
    assert_eq!(combat.opposing[0].tavern_tier, Some(2));
    assert_eq!(combat.setup.first_attacker, Some(CombatSide::Friendly));
    assert_eq!(combat.setup.first_attacker_position, Some(1));
    assert_eq!(combat.setup.damage_cap, Some(DamageCap::Capped(5)));
    assert_eq!(combat.setup.friendly.effective_health, Some(34));
    assert_eq!(combat.setup.friendly.tavern_tier, Some(3));
    assert_eq!(combat.setup.opposing.effective_health, Some(33));
    assert_eq!(combat.setup.opposing.tavern_tier, Some(2));
    assert_eq!(combat.observed_damage, None);
}

#[test]
fn reads_knight_counters_attached_to_the_current_warband_players() {
    let counters = "FULL_ENTITY - Creating ID=400 CardID=BG25_008pe
tag=CONTROLLER value=7
tag=ATTACHED value=20
tag=ZONE value=SETASIDE
TAG_CHANGE Entity=400 tag=TAG_SCRIPT_DATA_NUM_1 value=4
FULL_ENTITY - Creating ID=401 CardID=BG25_008pe
tag=CONTROLLER value=15
tag=ATTACHED value=21
tag=ZONE value=PLAY
tag=TAG_SCRIPT_DATA_NUM_1 value=9
FULL_ENTITY - Creating ID=402 CardID=BG25_008pe
tag=CONTROLLER value=15
tag=ATTACHED value=21
tag=ZONE value=REMOVEDFROMGAME
tag=TAG_SCRIPT_DATA_NUM_1 value=44
FULL_ENTITY - Creating ID=403 CardID=BG25_011pe
tag=CONTROLLER value=15
tag=ATTACHED value=21
tag=ZONE value=PLAY
tag=TAG_SCRIPT_DATA_NUM_1 value=62
";
    let log = SAMPLE.replacen(
        "BLOCK_START BlockType=ATTACK Entity=200",
        &format!("{counters}BLOCK_START BlockType=ATTACK Entity=200"),
        1,
    );
    let mut tracker = Tracker::default();
    ingest(&mut tracker, &log);
    let fight = &tracker.snapshot().unwrap().fights[0];
    assert_eq!(fight.setup.friendly.eternal_knight_deaths, Some(4));
    assert_eq!(fight.setup.opposing.eternal_knight_deaths, Some(9));
    assert_eq!(fight.setup.opposing.undead_attack_bonus, Some(62));
}

#[test]
fn snapshots_blood_gems_from_each_warband_without_using_the_shared_shop_player() {
    let tags = "TAG_CHANGE Entity=20 tag=BACON_BLOODGEMBUFFATKVALUE value=3
TAG_CHANGE Entity=20 tag=BACON_BLOODGEMBUFFHEALTHVALUE value=5
TAG_CHANGE Entity=21 tag=BACON_BLOODGEMBUFFATKVALUE value=99
TAG_CHANGE Entity=21 tag=BACON_BLOODGEMBUFFHEALTHVALUE value=99
TAG_CHANGE Entity=201 tag=BACON_BLOODGEMBUFFATKVALUE value=7
TAG_CHANGE Entity=201 tag=BACON_BLOODGEMBUFFHEALTHVALUE value=11
";
    let snapshot = |tags: &str| {
        let log = SAMPLE.replacen(
            "BLOCK_START BlockType=ATTACK Entity=200",
            &format!("{tags}BLOCK_START BlockType=ATTACK Entity=200"),
            1,
        );
        let mut tracker = Tracker::default();
        ingest(&mut tracker, &log);
        tracker.snapshot().unwrap().fights[0].setup
    };
    let setup = snapshot(tags);
    let stats =
        |fighter: bg_state_engine::Fighter| fighter.blood_gem.map(|gem| (gem.attack, gem.health));
    assert_eq!(stats(setup.friendly), Some((3, 5)));
    assert_eq!(stats(setup.opposing), Some((7, 11)));
    let reset = format!("{tags}TAG_CHANGE Entity=201 tag=BACON_BLOODGEMBUFFATKVALUE value=0\n");
    assert_eq!(stats(snapshot(&reset).opposing), None);
}

#[test]
fn records_only_damage_from_the_confirmed_combat_hero_strike() {
    let mut tracker = Tracker::default();
    ingest(&mut tracker, SAMPLE);
    ingest(
        &mut tracker,
        "BLOCK_START BlockType=ATTACK Entity=89 EffectCardId= Target=0 SubOption=-1
TAG_CHANGE Entity=GameEntity tag=PROPOSED_DEFENDER value=100
TAG_CHANGE Entity=100 tag=DAMAGE value=5
BLOCK_END",
    );
    assert_eq!(tracker.snapshot().unwrap().fights[0].observed_damage, None);
    ingest(
        &mut tracker,
        "BLOCK_START BlockType=TRIGGER Entity=20 EffectCardId= Target=0 SubOption=-1
BLOCK_START BlockType=ATTACK Entity=201 EffectCardId= Target=0 SubOption=-1
TAG_CHANGE Entity=GameEntity tag=PROPOSED_DEFENDER value=89
TAG_CHANGE Entity=89 tag=ARMOR value=4
TAG_CHANGE Entity=GameEntity tag=PROPOSED_DEFENDER value=0
BLOCK_END
BLOCK_END
TAG_CHANGE Entity=89 tag=DAMAGE value=10
TAG_CHANGE Entity=GameEntity tag=TURN value=3",
    );
    let snapshot = tracker.snapshot().unwrap();
    assert_eq!(snapshot.fights[0].observed_damage, Some(-2));
    assert_eq!(snapshot.fights[0].setup.friendly.effective_health, Some(34));
}

#[test]
fn recovers_zero_attack_from_a_full_minion_creation() {
    let mut tracker = Tracker::default();
    ingest(&mut tracker, &SAMPLE.replace("tag=ATK value=4\n", ""));
    let snapshot = tracker.snapshot().unwrap();
    assert_eq!(snapshot.fights[0].friendly[0].attack, Some(0));
    assert_eq!(snapshot.fights[0].opposing[0].attack, Some(3));
}

#[test]
fn reconnect_preserves_previous_fights_and_triplicate_baselines() {
    let mut tracker = Tracker::default();
    ingest(&mut tracker, SAMPLE);
    ingest(
        &mut tracker,
        "CREATE_GAME
GameEntity EntityID=19
tag=TURN value=2
game:GameType=GT_BATTLEGROUNDS
FULL_ENTITY - Creating ID=100 CardID=BG_HERO_RIVAL
tag=PLAYER_TRIPLES value=1
TAG_CHANGE Entity=GameEntity tag=TURN value=3
TAG_CHANGE Entity=100 tag=PLAYER_TRIPLES value=2",
    );
    let snapshot = tracker.snapshot().unwrap();
    assert_eq!(snapshot.match_number, 1);
    assert_eq!(snapshot.fights.len(), 1);
    assert_eq!(snapshot.actions.len(), 1);
    assert_eq!(
        snapshot
            .triples
            .iter()
            .map(|triple| triple.increase)
            .sum::<u16>(),
        2
    );
}

#[test]
fn duos_only_publishes_a_teammate_with_a_unique_observed_team() {
    let mut tracker = Tracker::default();
    ingest(
        &mut tracker,
        "CREATE_GAME
GameEntity EntityID=19
Player EntityID=20 PlayerID=7
tag=TEAM_ID value=2
Player EntityID=30 PlayerID=11
tag=TEAM_ID value=2
tag=RESOURCES value=9
tag=RESOURCES_USED value=2
game:GameType=GT_BATTLEGROUNDS_DUO
game:PlayerID=7, PlayerName=Fixture Player#123",
    );
    let observation = tracker.snapshot().unwrap().teammate.unwrap();
    assert_eq!((observation.seat, observation.gold), (11, Some(7)));
    ingest(
        &mut tracker,
        "Player EntityID=31 PlayerID=12
tag=TEAM_ID value=2",
    );
    assert!(tracker.snapshot().unwrap().teammate.is_none());
}

#[test]
fn recruit_timer_uses_local_timeout_and_action_start() {
    let mut tracker = Tracker::default();
    ingest(
        &mut tracker,
        "CREATE_GAME
GameEntity EntityID=19
Player EntityID=20 PlayerID=7
tag=TIMEOUT value=45
Player EntityID=21 PlayerID=15
tag=TIMEOUT value=90
game:GameType=GT_BATTLEGROUNDS
game:PlayerID=7, PlayerName=Fixture Player#123
TAG_CHANGE Entity=GameEntity tag=TURN value=1",
    );
    assert!(tracker.snapshot().unwrap().recruit_timer.is_none());
    let line = |clock: &str, event: &str| {
        format!("D {clock} GameState.DebugPrintPower() - TAG_CHANGE {event}")
    };
    for entry in [
        line(
            "23:59:54.500",
            "Entity=GameEntity tag=STEP value=MAIN_ACTION",
        ),
        line(
            "23:59:56.500",
            "Entity=GameEntity tag=STEP value=MAIN_ACTION",
        ),
        line("23:59:57.500", "Entity=21 tag=TIMEOUT value=5"),
        line(
            "23:59:58.500",
            "Entity=Fixture Player#123 tag=TIMEOUT value=60",
        ),
    ] {
        tracker.ingest(entry.as_bytes());
    }
    let snapshot = tracker.snapshot().unwrap();
    let timer = snapshot.recruit_timer.unwrap();
    assert_eq!(timer.seconds, 45);
    assert_eq!(timer.remaining_ms(4500), 35_000);
    assert_eq!(timer.remaining_ms(50_000), 0);
    assert_eq!(snapshot.reported_timeout_seconds, Some(60));
    ingest(
        &mut tracker,
        "TAG_CHANGE Entity=GameEntity tag=STEP value=MAIN_END",
    );
    assert!(tracker.snapshot().unwrap().recruit_timer.is_none());
    ingest(
        &mut tracker,
        "TAG_CHANGE Entity=GameEntity tag=TURN value=2
TAG_CHANGE Entity=GameEntity tag=STEP value=MAIN_ACTION
TAG_CHANGE Entity=GameEntity tag=TURN value=3
TAG_CHANGE Entity=GameEntity tag=STEP value=MAIN_ACTION",
    );
    assert_eq!(
        tracker.snapshot().unwrap().recruit_timer.unwrap().seconds,
        60
    );
}

#[test]
fn reads_player_counters_blood_gem_scaling_and_tag_transfer_tags() {
    let extras = "FULL_ENTITY - Creating ID=410 CardID=BG26_159pe
tag=CARDTYPE value=ENCHANTMENT
tag=CONTROLLER value=7
tag=ATTACHED value=20
tag=ZONE value=SETASIDE
tag=TAG_SCRIPT_DATA_NUM_1 value=4
tag=TAG_SCRIPT_DATA_NUM_2 value=6
FULL_ENTITY - Creating ID=411 CardID=BG26_159pe
tag=CARDTYPE value=ENCHANTMENT
tag=CONTROLLER value=15
tag=ATTACHED value=21
tag=ZONE value=PLAY
tag=TAG_SCRIPT_DATA_NUM_1 value=9
tag=TAG_SCRIPT_DATA_NUM_2 value=11
FULL_ENTITY - Creating ID=412 CardID=BG22_HERO_305tpe
tag=CARDTYPE value=ENCHANTMENT
tag=CONTROLLER value=7
tag=ATTACHED value=20
tag=ZONE value=SETASIDE
tag=TAG_SCRIPT_DATA_NUM_1 value=3
FULL_ENTITY - Creating ID=413 CardID=BG_TTN_401pe
tag=CARDTYPE value=ENCHANTMENT
tag=CONTROLLER value=15
tag=ATTACHED value=21
tag=ZONE value=PLAY
tag=TAG_SCRIPT_DATA_NUM_1 value=5
FULL_ENTITY - Creating ID=414 CardID=BG34_402pe
tag=CARDTYPE value=ENCHANTMENT
tag=CONTROLLER value=7
tag=ATTACHED value=20
tag=ZONE value=PLAY
tag=TAG_SCRIPT_DATA_NUM_1 value=2
tag=TAG_SCRIPT_DATA_NUM_2 value=4
FULL_ENTITY - Creating ID=415 CardID=Bacon_TagTransferPlayerE
tag=CARDTYPE value=ENCHANTMENT
tag=CONTROLLER value=7
tag=ATTACHED value=20
tag=ZONE value=PLAY
tag=3088 value=12
tag=3809 value=15
tag=4768 value=4
tag=4799 value=2
tag=4837 value=1
FULL_ENTITY - Creating ID=416 CardID=Bacon_TagTransferPlayerE
tag=CARDTYPE value=ENCHANTMENT
tag=CONTROLLER value=15
tag=ATTACHED value=21
tag=ZONE value=PLAY
tag=3088 value=8
tag=3809 value=10
tag=4768 value=5
TAG_CHANGE Entity=20 tag=NUM_SPELLS_PLAYED_THIS_GAME value=15
";
    let log = SAMPLE.replacen(
        "BLOCK_START BlockType=ATTACK Entity=200",
        &format!("{extras}BLOCK_START BlockType=ATTACK Entity=200"),
        1,
    );
    let mut tracker = Tracker::default();
    ingest(&mut tracker, &log);
    let snapshot = tracker.snapshot().unwrap();
    assert_eq!(snapshot.scaling.get("3088"), Some(&12));
    assert_eq!(snapshot.scaling.get("3809"), Some(&15));
    assert_eq!(snapshot.scaling.get("4768"), Some(&4));
    assert_eq!(snapshot.scaling.get("4799"), Some(&2));
    assert_eq!(snapshot.scaling.get("4837"), Some(&1));
    assert_eq!(
        snapshot.scaling.get("NUM_SPELLS_PLAYED_THIS_GAME"),
        Some(&15)
    );

    let fight = &snapshot.fights[0];
    assert_eq!(
        fight.setup.friendly.blood_gem.map(|g| (g.attack, g.health)),
        Some((5, 7))
    );
    assert_eq!(
        fight.setup.opposing.blood_gem.map(|g| (g.attack, g.health)),
        Some((10, 12))
    );
    assert_eq!(fight.setup.friendly.whelps_summoned, Some(3));
    assert_eq!(fight.setup.opposing.automatons_summoned, Some(5));
    assert_eq!(fight.setup.friendly.spells_cast_this_game, Some(15));
    assert_eq!(fight.setup.friendly.tavern_spells_cast_this_game, Some(12));
    assert_eq!(fight.setup.friendly.discards_this_game, Some(4));
    assert_eq!(fight.setup.opposing.spells_cast_this_game, Some(10));
    assert_eq!(fight.setup.opposing.tavern_spells_cast_this_game, Some(8));
    assert_eq!(fight.setup.opposing.discards_this_game, Some(5));

    let side_snap = fight.snapshot.as_ref().unwrap();
    assert_eq!(side_snap.friendly.tavern_spells_cast_this_game(), Some(12));
    assert_eq!(side_snap.friendly.spells_cast_this_game(), Some(15));
    assert_eq!(side_snap.friendly.discards_this_game(), Some(4));
    assert_eq!(
        side_snap.friendly.golden_minions_played_this_game(),
        Some(2)
    );
    assert_eq!(side_snap.friendly.spells_cast_this_turn(), Some(1));
    assert_eq!(side_snap.friendly.whelps_summoned(), Some(3));
    assert_eq!(side_snap.friendly.burgeoning_whelp_bonus(), Some((2, 4)));
    assert_eq!(side_snap.opposing.automatons_summoned(), Some(5));
    assert_eq!(side_snap.opposing.tavern_spells_cast_this_game(), Some(8));
    assert_eq!(side_snap.opposing.discards_this_game(), Some(5));
}

#[test]
fn detects_kel_thuzad_ghost_when_opponent_side_ghostly_is_unset() {
    let log = SAMPLE
        .replace(
            "FULL_ENTITY - Creating ID=201 CardID=BG_HERO_RIVAL",
            "FULL_ENTITY - Creating ID=201 CardID=TB_BaconShop_HERO_KelThuzad",
        )
        .replace(
            "TAG_CHANGE Entity=201 tag=BACON_COMBAT_PHASE_HERO value=1",
            "tag=BACON_IS_KEL_THUZAD value=1\nTAG_CHANGE Entity=201 tag=BACON_COMBAT_PHASE_HERO value=1",
        );
    let mut tracker = Tracker::default();
    ingest(&mut tracker, &log);
    let fight = &tracker.fights()[0];
    assert_eq!(fight.observed_ghost, Some(true));
    assert!(
        fight
            .snapshot
            .as_ref()
            .unwrap()
            .opposing
            .hero
            .as_ref()
            .unwrap()
            .is_kel_thuzad()
    );
}

#[test]
fn duos_captures_teammate_snapshot_and_multi_wave_combats() {
    let log = "CREATE_GAME
GameEntity EntityID=19
Player EntityID=20 PlayerID=1
tag=TEAM_ID value=2
tag=HERO_ENTITY value=100
Player EntityID=21 PlayerID=2
tag=TEAM_ID value=2
tag=HERO_ENTITY value=101
tag=RESOURCES value=8
tag=RESOURCES_USED value=3
Player EntityID=22 PlayerID=3
tag=TEAM_ID value=5
tag=HERO_ENTITY value=102
Player EntityID=23 PlayerID=4
tag=TEAM_ID value=5
tag=HERO_ENTITY value=103
game:GameType=GT_BATTLEGROUNDS_DUO
game:PlayerID=1, PlayerName=Local#1
FULL_ENTITY - Creating ID=100 CardID=BG_HERO_LOCAL
tag=CARDTYPE value=HERO
tag=CONTROLLER value=1
tag=ZONE value=PLAY
tag=HEALTH value=30
FULL_ENTITY - Creating ID=101 CardID=BG_HERO_ALLY
tag=CARDTYPE value=HERO
tag=CONTROLLER value=2
tag=ZONE value=PLAY
tag=PLAYER_TECH_LEVEL value=4
tag=HEALTH value=30
tag=DAMAGE value=4
tag=ARMOR value=5
FULL_ENTITY - Creating ID=102 CardID=BG_HERO_ENEMY_1
tag=CARDTYPE value=HERO
tag=CONTROLLER value=3
tag=ZONE value=PLAY
tag=BACON_COMBAT_PHASE_HERO value=1
FULL_ENTITY - Creating ID=103 CardID=BG_HERO_ENEMY_2
tag=CARDTYPE value=HERO
tag=CONTROLLER value=4
tag=ZONE value=PLAY
FULL_ENTITY - Creating ID=201 CardID=BGDUO31_208pe
tag=CARDTYPE value=ENCHANTMENT
tag=CONTROLLER value=2
tag=ATTACHED value=21
tag=ZONE value=PLAY
tag=TAG_SCRIPT_DATA_NUM_1 value=3
FULL_ENTITY - Creating ID=202 CardID=BG_HAND_ALLY
tag=CARDTYPE value=MINION
tag=CONTROLLER value=2
tag=ZONE value=HAND
tag=ATK value=10
tag=HEALTH value=20
FULL_ENTITY - Creating ID=203 CardID=BG30_MagicItem_999
tag=CARDTYPE value=BATTLEGROUND_TRINKET
tag=CONTROLLER value=2
tag=ZONE value=PLAY
FULL_ENTITY - Creating ID=204 CardID=BG20_HERO_101p
tag=CARDTYPE value=HERO_POWER
tag=CONTROLLER value=2
tag=ZONE value=PLAY
FULL_ENTITY - Creating ID=205 CardID=BG24_Reward_001
tag=CARDTYPE value=BATTLEGROUND_QUEST_REWARD
tag=CONTROLLER value=2
tag=ZONE value=PLAY
FULL_ENTITY - Creating ID=301 CardID=BG_ALLY_MINION
tag=CARDTYPE value=MINION
tag=CONTROLLER value=2
tag=ZONE value=PLAY
tag=ZONE_POSITION value=1
tag=ATK value=9
tag=HEALTH value=9
FULL_ENTITY - Creating ID=302 CardID=BG_LOCAL_MINION
tag=CARDTYPE value=MINION
tag=CONTROLLER value=1
tag=ZONE value=PLAY
tag=ZONE_POSITION value=1
tag=ATK value=6
tag=HEALTH value=6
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
TAG_CHANGE Entity=GameEntity tag=TURN value=1
TAG_CHANGE Entity=GameEntity tag=TURN value=2
TAG_CHANGE Entity=102 tag=BACON_COMBAT_PHASE_HERO value=1
BLOCK_START BlockType=ATTACK Entity=301 EffectCardId= Target=401 SubOption=-1
BLOCK_END
BLOCK_START BlockType=ATTACK Entity=302 EffectCardId= Target=402 SubOption=-1
BLOCK_END
TAG_CHANGE Entity=GameEntity tag=TURN value=3";
    let mut tracker = Tracker::default();
    ingest(&mut tracker, log);

    let snapshot = tracker.snapshot().unwrap();
    let teammate = snapshot.teammate.as_ref().unwrap();
    assert_eq!(teammate.seat, 2);
    assert_eq!(teammate.effective_health, Some(31));
    assert_eq!(
        teammate.fighter.and_then(|f| f.sanlayn_scribe_deaths),
        Some(3)
    );
    assert_eq!(teammate.hand().len(), 1);
    assert_eq!(teammate.hand()[0].card_id.as_deref(), Some("BG_HAND_ALLY"));
    assert_eq!(teammate.trinkets().len(), 1);
    assert_eq!(teammate.hero_powers().len(), 1);
    assert_eq!(teammate.quests().len(), 1);
    assert_eq!(
        teammate
            .snapshot
            .as_ref()
            .and_then(|s| s.sanlayn_scribe_deaths()),
        Some(3)
    );
    assert_eq!(
        tracker.teammate_snapshot().unwrap().hand[0]
            .card_id
            .as_deref(),
        Some("BG_HAND_ALLY")
    );

    let waves = tracker.duos_fights_for_round(1);
    assert_eq!(waves.len(), 2);
    assert_eq!(
        (
            waves[0].wave,
            waves[0].friendly_seat,
            waves[0].opposing_seat,
            waves[0].friendly_is_teammate
        ),
        (1, 2, 3, true)
    );
    assert_eq!(
        waves[0].combat.friendly[0].card_id.as_deref(),
        Some("BG_ALLY_MINION")
    );
    assert_eq!(
        waves[0].combat.opposing[0].card_id.as_deref(),
        Some("BG_ENEMY_1_MINION")
    );
    assert_eq!(
        waves[0].combat.setup.friendly.sanlayn_scribe_deaths,
        Some(3)
    );
    assert_eq!(
        (
            waves[1].wave,
            waves[1].friendly_seat,
            waves[1].opposing_seat,
            waves[1].friendly_is_teammate
        ),
        (2, 1, 4, false)
    );
    assert_eq!(
        waves[1].combat.friendly[0].card_id.as_deref(),
        Some("BG_LOCAL_MINION")
    );
    assert_eq!(
        waves[1].combat.opposing[0].card_id.as_deref(),
        Some("BG_ENEMY_2_MINION")
    );
    assert_eq!(tracker.fights()[0].observed_damage, None);
}
