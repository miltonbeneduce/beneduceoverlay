#[test]
fn wingmen_replay_requires_matching_boards_and_the_expected_opening_buff() {
    let mut fight = demo_fight();
    let mut snapshot = bg_state_engine::CombatSnapshot::default();
    snapshot
        .friendly
        .hero_powers
        .push(bg_state_engine::EntityState {
            card_id: Some(super::WINGMEN.into()),
            ..Default::default()
        });
    let snapshot = std::sync::Arc::new(snapshot);
    fight.snapshot = Some(snapshot.clone());
    let mut friendly = fight.friendly.clone();
    let unit = &mut friendly[0];
    unit.attack = unit.attack.map(|attack| attack - 2);
    unit.health = unit.health.map(|health| health - 1);
    fight.start = Some(std::sync::Arc::new(bg_state_engine::CombatStart {
        clock: String::new(),
        friendly,
        opposing: fight.opposing.clone(),
        setup: Default::default(),
        snapshot: Some(snapshot),
    }));
    assert_eq!(
        super::verified_wingmen_start(&fight),
        Some(super::WingmenOpening {
            side: bg_state_engine::CombatSide::Friendly,
            confirmed: false,
            enemy_empty: false,
        })
    );
    let result = super::estimate(&fight, &[], crate::Settings::default()).unwrap();
    assert!(result.unsupported_effects.iter().any(|effect| {
        effect.card_id.as_deref() == Some(super::WINGMEN)
            && effect.detail.contains("simulated from both snapshots")
    }));
    fight.setup.first_attack_wingmen_source = Some(42);
    let before = std::sync::Arc::make_mut(fight.start.as_mut().unwrap());
    let before_snapshot = std::sync::Arc::make_mut(before.snapshot.as_mut().unwrap());
    before_snapshot.friendly.hero_powers.clear();
    let after = std::sync::Arc::make_mut(fight.snapshot.as_mut().unwrap());
    after.friendly.hero_powers.clear();
    after.friendly.minions = vec![bg_state_engine::EntityState {
        entity_id: fight.friendly[0].entity_id,
        enchantments: vec![bg_state_engine::EntityState {
            entity_id: 50,
            card_id: Some(super::WINGMEN_BUFF.into()),
            tags: [
                ("CREATOR".into(), "42".into()),
                ("ATTACHED".into(), fight.friendly[0].entity_id.to_string()),
            ]
            .into(),
            ..Default::default()
        }],
        ..Default::default()
    }];
    assert!(super::verified_wingmen_start(&fight).unwrap().confirmed);
    after_change_creator(&mut fight, "99");
    assert_eq!(super::verified_wingmen_start(&fight), None);
    after_change_creator(&mut fight, "42");
    let after = std::sync::Arc::make_mut(fight.snapshot.as_mut().unwrap());
    assert!(!super::has_other_opening_effect(after));
    after
        .opposing
        .hero_powers
        .push(bg_state_engine::EntityState {
            card_id: Some(super::TENTACULAR.into()),
            ..Default::default()
        });
    assert!(super::has_other_opening_effect(after));
    fight.friendly[0].health = Some(999);
    assert_eq!(super::verified_wingmen_start(&fight), None);
}
fn after_change_creator(fight: &mut bg_state_engine::Combat, creator: &str) {
    let after = std::sync::Arc::make_mut(fight.snapshot.as_mut().unwrap());
    after.friendly.minions[0].enchantments[0]
        .tags
        .insert("CREATOR".into(), creator.into());
}
#[test]
fn active_effects_without_card_ids_remain_visible_by_entity_id() {
    let mut warnings = Vec::new();
    for entity_id in [18, 27] {
        super::classify_entity(
            &mut warnings,
            Some(bg_state_engine::CombatSide::Opposing),
            super::EffectSource::Trinket,
            &bg_state_engine::EntityState {
                entity_id,
                ..Default::default()
            },
            None,
        );
    }
    assert_eq!(warnings.len(), 2);
    assert_eq!(warnings[0].name, "Entity 18");
    assert_eq!(warnings[1].name, "Entity 27");
}
use super::*;

fn deity_side(tags: &[(&str, &str)], player: &[(&str, &str)]) -> bg_state_engine::SideSnapshot {
    let entity = |card: Option<&str>, zone: Option<&str>, tags: &[(&str, &str)]| {
        bg_state_engine::EntityState {
            card_id: card.map(str::to_owned),
            zone: zone.map(str::to_owned),
            tags: tags
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
            ..Default::default()
        }
    };
    bg_state_engine::SideSnapshot {
        player: Some(entity(None, None, player)),
        other: vec![entity(Some("BG_OldGod"), Some("SECRET"), tags)],
        ..Default::default()
    }
}

#[test]
fn secret_deity_reads_kind_progress_and_stats_from_the_log() {
    let side = deity_side(
        &[
            ("TAG_SCRIPT_DATA_NUM_1", "4"),
            ("TAG_SCRIPT_DATA_NUM_6", "132532"),
            ("TAG_SCRIPT_DATA_NUM_2", "3"),
        ],
        &[
            ("BACON_OLD_GOD_ATTACK", "55"),
            ("BACON_OLD_GOD_HEALTH", "58"),
        ],
    );
    let deity = secret_deity(&side).unwrap().unwrap();
    assert_eq!(
        (deity.kind, deity.golden, deity.remaining),
        (DeityKind::YShaarj, false, 4)
    );
    assert_eq!((deity.attack, deity.health), (55, 58));
    // Already awakened before the first attack.
    let done = deity_side(
        &[
            ("TAG_SCRIPT_DATA_NUM_1", "0"),
            ("TAG_SCRIPT_DATA_NUM_6", "132532"),
        ],
        &[],
    );
    assert!(secret_deity(&done).unwrap().is_none());
    // Y'Shaarj would copy Aberrations that died during Start of Combat.
    let early = deity_side(
        &[
            ("TAG_SCRIPT_DATA_NUM_1", "3"),
            ("TAG_SCRIPT_DATA_NUM_6", "132532"),
        ],
        &[],
    );
    assert!(secret_deity(&early).is_err());
    let cthun = deity_side(
        &[
            ("TAG_SCRIPT_DATA_NUM_1", "2"),
            ("TAG_SCRIPT_DATA_NUM_6", "134633"),
        ],
        &[],
    );
    let deity = secret_deity(&cthun).unwrap().unwrap();
    assert_eq!(
        (
            deity.kind,
            deity.golden,
            deity.remaining,
            deity.attack,
            deity.health
        ),
        (DeityKind::CThun, true, 2, 1, 1)
    );
    let unknown = deity_side(&[("TAG_SCRIPT_DATA_NUM_6", "1")], &[]);
    assert!(secret_deity(&unknown).is_err());

    // Numeric Blizzard tags (4914/4915/2519) and non-positive overwrite tags must fall through cleanly.
    let numeric_cthun = deity_side(
        &[
            ("TAG_SCRIPT_DATA_NUM_1", "4"),
            ("2519", "130610"),
            ("BACON_EVOLUTION_CARD_OVERWRITE_ATK", "0"),
            ("BACON_EVOLUTION_CARD_OVERWRITE_HEALTH", "0"),
        ],
        &[("4914", "37"), ("4915", "41")],
    );
    let deity = secret_deity(&numeric_cthun).unwrap().unwrap();
    assert_eq!(
        (
            deity.kind,
            deity.golden,
            deity.remaining,
            deity.attack,
            deity.health
        ),
        (DeityKind::CThun, false, 4, 37, 41)
    );
}

fn demo_fight() -> Combat {
    let mut tracker = bg_state_engine::Tracker::default();
    for line in include_str!("../../../examples/combat-demo.log").lines() {
        tracker.ingest(line.as_bytes());
    }
    let snapshot = tracker.snapshot().unwrap();
    snapshot.fights.into_iter().next().unwrap()
}

#[test]
fn decodes_innate_attack_immunity_and_invulnerability_on_the_logged_carrier() {
    let mut fight = demo_fight();
    fight.friendly[0].card_id = Some("BG34_Treasure_990_G".into());
    fight.opposing[0]
        .enchantments
        .push(bg_state_engine::EntityState {
            card_id: Some(crate::rules::INVULNERABILITY.into()),
            ..Default::default()
        });
    let friendly_obs = super::board_minions(&fight.friendly, &[], fight.setup.friendly).unwrap();
    assert!(
        friendly_obs[0]
            .stats
            .keywords
            .contains(&crate::Keyword::ImmuneWhileAttacking)
    );
    assert!(
        !friendly_obs[0]
            .stats
            .temporary_keywords
            .contains(&crate::Keyword::ImmuneWhileAttacking)
    );

    let opposing_obs = super::board_minions(&fight.opposing, &[], fight.setup.opposing).unwrap();
    assert!(
        opposing_obs[0]
            .stats
            .temporary_keywords
            .contains(&crate::Keyword::ImmuneWhileAttacking)
    );
    assert!(
        !opposing_obs[0]
            .stats
            .keywords
            .contains(&crate::Keyword::ImmuneWhileAttacking)
    );
}

#[test]
fn reconstructs_and_estimates_the_packaged_combat_from_log_entries() {
    let fight = demo_fight();
    assert_eq!(fight.observed_damage, Some(5));
    let estimate = estimate(&fight, &[], Settings::default()).unwrap();
    assert_eq!(estimate.cards_absent_from_catalog, 2);
    assert!(estimate.simulation.exact);
    assert_eq!(estimate.simulation.wins, 1);
    assert_eq!(estimate.simulation.damage.distribution[0].damage, 5);
}

#[test]
fn tentacular_replay_requires_readiness_and_never_reuses_a_logged_summon() {
    let mut fight = demo_fight();
    let minion = fight.friendly[0].clone();
    fight.friendly = (1..=crate::MAX_BOARD_SIZE as u8)
        .map(|position| bg_state_engine::Minion {
            entity_id: 40 + u32::from(position),
            position,
            attack: Some(1),
            health: Some(1),
            ..minion.clone()
        })
        .collect();
    fight.opposing[0].attack = Some(30);
    fight.opposing[0].health = Some(30);
    let mut snapshot = fight.snapshot.as_ref().unwrap().as_ref().clone();
    snapshot
        .friendly
        .hero_powers
        .push(bg_state_engine::EntityState {
            entity_id: 12,
            card_id: Some(super::TENTACULAR.into()),
            tags: [
                ("TAG_SCRIPT_DATA_NUM_1".into(), "40".into()),
                ("TAG_SCRIPT_DATA_NUM_2".into(), "1".into()),
            ]
            .into(),
            ..Default::default()
        });
    fight.snapshot = Some(std::sync::Arc::new(snapshot.clone()));
    let ready = estimate(&fight, &[], Settings::default()).unwrap();
    assert_eq!(ready.simulation.wins, ready.simulation.completed);
    let is_tentacular =
        |effect: &super::UnsupportedEffect| effect.card_id.as_deref() == Some(super::TENTACULAR);
    assert!(!ready.unsupported_effects.iter().any(is_tentacular));

    snapshot.friendly.hero_powers[0]
        .tags
        .remove("TAG_SCRIPT_DATA_NUM_2");
    fight.snapshot = Some(std::sync::Arc::new(snapshot.clone()));
    let unknown = estimate(&fight, &[], Settings::default()).unwrap();
    assert_eq!(unknown.simulation.losses, unknown.simulation.completed);
    assert!(unknown.unsupported_effects.iter().any(is_tentacular));

    snapshot.friendly.hero_powers[0]
        .tags
        .insert("TAG_SCRIPT_DATA_NUM_2".into(), "0".into());
    assert!(super::logged_tentacular(&snapshot.friendly, 7).is_err());
    snapshot
        .friendly
        .minions
        .push(bg_state_engine::EntityState {
            entity_id: 47,
            card_id: Some("BG23_HERO_201pt6".into()),
            tags: [("CREATOR".into(), "12".into())].into(),
            ..Default::default()
        });
    assert_eq!(super::logged_tentacular(&snapshot.friendly, 7), Ok(None));
}

#[test]
fn phylactery_uses_the_logged_carrier_and_warns_when_it_cannot_be_resolved() {
    let fight_with_carrier = |attached| {
        let opening = format!(
            "FULL_ENTITY - Creating ID=12 CardID=BG20_HERO_282p\n\
             tag=CARDTYPE value=HERO_POWER\n\
             tag=CONTROLLER value=1\n\
             tag=ZONE value=PLAY\n\
             FULL_ENTITY - Creating ID=32 CardID=BG22_001t2\n\
             tag=CARDTYPE value=MINION\n\
             tag=CONTROLLER value=1\n\
             tag=ZONE value=PLAY\n\
             tag=ZONE_POSITION value=2\n\
             tag=ATK value=3\n\
             tag=HEALTH value=2\n\
             tag=TECH_LEVEL value=1\n\
             FULL_ENTITY - Creating ID=33 CardID=BG20_HERO_282pe2\n\
             tag=CARDTYPE value=ENCHANTMENT\n\
             tag=CONTROLLER value=1\n\
             tag=ZONE value=PLAY\n\
             tag=ATTACHED value={attached}\n\
             TAG_CHANGE Entity=30 tag=DEATHRATTLE value=1\n\
             TAG_CHANGE Entity=30 tag=ATK value=2\n\
             TAG_CHANGE Entity=30 tag=HEALTH value=3\n\
             TAG_CHANGE Entity=30 tag=DAMAGE value=1\n\
             TAG_CHANGE Entity=31 tag=ATK value=3\n\
             TAG_CHANGE Entity=31 tag=HEALTH value=5"
        );
        let log = include_str!("../../../examples/combat-demo.log")
            .replace("DEMO_FRIENDLY_HERO", "TB_BaconShop_HERO_01")
            .replace("DEMO_OPPONENT_HERO", "TB_BaconShop_HERO_02")
            .replace("DEMO_FRIENDLY_MINION", "BG22_001t2")
            .replace("DEMO_OPPONENT_MINION", "BG22_HERO_305t");
        let mut tracker = bg_state_engine::Tracker::default();
        for line in log.lines() {
            if line.contains("BlockType=ATTACK Entity=30") {
                for tag in opening.lines() {
                    let event = format!("D 10:00:04.0000000 GameState.DebugPrintPower() - {tag}");
                    tracker.ingest(event.as_bytes());
                }
            }
            tracker.ingest(line.as_bytes());
        }
        tracker.snapshot().unwrap().fights.remove(0)
    };
    let cards = bg_card_db::import(r#"[
        {"id":"BG22_001t2","dbfId":42,"name":"Devilsaur","type":"MINION","set":"BATTLEGROUNDS","techLevel":4},
        {"id":"BG22_HERO_305t","dbfId":43,"name":"Onyxian Whelp","type":"MINION","set":"BATTLEGROUNDS","techLevel":2}
    ]"#.as_bytes()).unwrap();
    let estimate = super::estimate(&fight_with_carrier(30), &cards, Settings::default()).unwrap();
    assert!(
        estimate.unsupported_effects.is_empty(),
        "{:?}",
        estimate.unsupported_effects
    );
    assert_eq!(estimate.simulation.wins, 1);

    let estimate = super::estimate(&fight_with_carrier(99), &cards, Settings::default()).unwrap();
    assert!(
        estimate
            .unsupported_effects
            .iter()
            .any(|effect| { effect.card_id.as_deref() == Some(super::FRAGRANT_PHYLACTERY) })
    );
    assert_eq!(estimate.simulation.ties, 1);
}

#[test]
fn opening_only_effects_retain_disappeared_cards_without_counting_persistent_ones_twice() {
    let mut fight = demo_fight();
    let mut before = fight.snapshot.as_ref().unwrap().as_ref().clone();
    before
        .friendly
        .hero_powers
        .push(bg_state_engine::EntityState {
            entity_id: 91,
            card_id: Some("DEMO_PERSISTENT_POWER".into()),
            ..Default::default()
        });
    fight.snapshot = Some(std::sync::Arc::new(before.clone()));
    before
        .friendly
        .hero_powers
        .push(bg_state_engine::EntityState {
            entity_id: 92,
            card_id: Some("DEMO_OPENING_POWER".into()),
            ..Default::default()
        });
    before.opposing.minions.push(bg_state_engine::EntityState {
        entity_id: 93,
        card_id: Some("DEMO_OPENING_MINION".into()),
        enchantments: vec![bg_state_engine::EntityState {
            entity_id: 94,
            card_id: Some("DEMO_OPENING_ENCHANTMENT".into()),
            ..Default::default()
        }],
        ..Default::default()
    });
    fight.start = Some(std::sync::Arc::new(bg_state_engine::CombatStart {
        clock: String::new(),
        friendly: fight.friendly.clone(),
        opposing: fight.opposing.clone(),
        setup: fight.setup,
        snapshot: Some(std::sync::Arc::new(before)),
    }));
    let estimate = super::estimate(&fight, &[], Settings::default()).unwrap();
    for id in [
        "DEMO_OPENING_POWER",
        "DEMO_OPENING_MINION",
        "DEMO_OPENING_ENCHANTMENT",
    ] {
        assert!(estimate.unsupported_effects.iter().any(|effect| {
            effect.card_id.as_deref() == Some(id)
                && effect.detail.starts_with("Before the first logged attack")
        }));
    }
    let occurrences: u32 = estimate
        .unsupported_effects
        .iter()
        .filter(|effect| effect.card_id.as_deref() == Some("DEMO_PERSISTENT_POWER"))
        .map(|effect| effect.count)
        .sum();
    assert_eq!(occurrences, 1);
}

#[test]
fn underrot_spawn_buffs_the_tentacle_it_just_summoned() {
    let mut fight = demo_fight();
    fight.friendly[0].card_id = Some("BG36_116".into());
    fight.friendly[0].attack = Some(2);
    fight.friendly[0].health = Some(2);
    fight.friendly[0].keywords.push("DEATHRATTLE".into());
    let triggered = estimate(&fight, &[], Settings::default()).unwrap();
    assert!(triggered.simulation.exact);
    assert_eq!(triggered.simulation.ties, 1);
    assert_eq!(triggered.minions_with_unmodeled_effects, 0);

    fight.friendly[0].keywords.clear();
    let silenced = estimate(&fight, &[], Settings::default()).unwrap();
    assert_eq!(silenced.simulation.losses, 1);
}

#[test]
fn golden_handless_forsaken_summons_two_reborn_hands() {
    let mut fight = demo_fight();
    fight.friendly[0].card_id = Some("BG25_010_G".into());
    fight.friendly[0].keywords.push("DEATHRATTLE".into());
    let decoded = board_minions(&fight.friendly, &[], Fighter::default()).unwrap();
    let spawn = decoded[0].stats.deathrattle.as_ref().unwrap();
    assert_eq!(
        (spawn.count, spawn.attack, spawn.health, spawn.tier),
        (2, 2, 1, 1)
    );
    assert_eq!(spawn.keywords, [Keyword::Reborn]);
}

#[test]
fn imports_titus_multiplier_only_when_the_aura_is_logged() {
    let mut fight = demo_fight();
    fight.friendly[0].card_id = Some("BG25_354_G".into());
    let silent = board_minions(&fight.friendly, &[], Fighter::default()).unwrap();
    assert_eq!(silent[0].stats.deathrattle_extra_triggers, 0);
    fight.friendly[0].keywords.push("AURA".into());
    let active = board_minions(&fight.friendly, &[], Fighter::default()).unwrap();
    assert_eq!(active[0].stats.deathrattle_extra_triggers, 2);
    assert!(active[0].unmodeled_effects.is_empty());
}

#[test]
fn deflector_uses_avenge_and_shield_dependent_taunt_from_power_log() {
    let log = include_str!("../../../examples/combat-demo.log")
        .replace("\r\n", "\n")
        .replace("DEMO_FRIENDLY_MINION", "BG34_405")
        .replace(
            "tag=TECH_LEVEL value=4\n",
            concat!(
                "tag=TECH_LEVEL value=4\n",
                "D 10:00:04.0000000 GameState.DebugPrintPower() - tag=AVENGE value=1\n",
                "D 10:00:04.0000000 GameState.DebugPrintPower() - tag=AURA value=1\n",
                "D 10:00:04.0000000 GameState.DebugPrintPower() - tag=DIVINE_SHIELD value=1\n",
                "D 10:00:04.0000000 GameState.DebugPrintPower() - tag=TAUNT value=1\n",
            ),
        );
    let mut tracker = bg_state_engine::Tracker::default();
    for line in log.lines() {
        tracker.ingest(line.as_bytes());
    }
    let snapshot = tracker.snapshot().unwrap();
    let decoded = board_minions(&snapshot.fights[0].friendly, &[], Fighter::default()).unwrap();
    let deflector = &decoded[0];
    assert_eq!(deflector.stats.avenge.unwrap().deaths.get(), 3);
    assert!(deflector.stats.taunt_while_shielded);
    assert_eq!(deflector.stats.keywords, [Keyword::DivineShield]);
    assert!(deflector.unmodeled_effects.is_empty());
}

#[test]
fn observed_summoner_requires_a_knight_counter() {
    let mut fight = demo_fight();
    fight.friendly[0].card_id = Some("BG25_009".into());
    fight.friendly[0].keywords.push("DEATHRATTLE".into());
    let units = board_minions(&fight.friendly, &[], fight.setup.friendly).unwrap();
    assert!(!units[0].unmodeled_effects.is_empty());
    assert!(units[0].stats.deathrattle.is_none());

    fight.setup.friendly.eternal_knight_deaths = Some(0);
    fight.setup.friendly.undead_attack_bonus = Some(6);
    let units = board_minions(&fight.friendly, &[], fight.setup.friendly).unwrap();
    let knight = units[0]
        .stats
        .deathrattle
        .as_ref()
        .unwrap()
        .summoned_knight
        .unwrap();
    assert_eq!(knight.previous_deaths, 0);
    assert_eq!(knight.undead_attack_bonus, 6);
    assert!(units[0].unmodeled_effects.is_empty());
}

#[test]
fn estimates_flag_a_logged_opener_outside_regular_order() {
    let mut fight = demo_fight();
    assert_eq!(fight.setup.first_attacker_position, Some(1));
    let mut extra = fight.friendly[0].clone();
    extra.entity_id += 200;
    extra.card_id = Some("DEMO_OPENING_ATTACKER".into());
    extra.position = 2;
    fight.friendly.push(extra);
    fight.setup.first_attacker_position = Some(2);
    let estimate = estimate(&fight, &[], Settings::default()).unwrap();
    assert_eq!(estimate.minions_with_unmodeled_effects, 1);
    let warning = estimate
        .coverage_warnings
        .iter()
        .find(|warning| warning.minion == "DEMO_OPENING_ATTACKER")
        .unwrap();
    assert_eq!(
        warning.unmodeled_effects,
        ["Logged opening attack differs from regular attack order"]
    );
}

#[test]
fn catalog_only_opening_effect_is_reported_by_name() {
    let mut fight = demo_fight();
    // Audacious Anchor's Start of Combat battles happen after the capture point.
    fight.friendly[0].card_id = Some("BG28_904".into());
    let cards = bg_card_db::import(
        br#"[{"id":"BG28_904","dbfId":1,"name":"Boom-in-a-Box","type":"MINION","set":"BATTLEGROUNDS","mechanics":["TAUNT","START_OF_COMBAT"]}]"#
            .as_slice(),
    ).unwrap();
    let estimate = estimate(&fight, &cards, Settings::default()).unwrap();
    let warning = &estimate.coverage_warnings[0];
    assert_eq!(warning.minion, "Boom-in-a-Box");
    assert_eq!(warning.unmodeled_effects, ["Opening sequence"]);
    assert!(!warning.catalog_entry_missing);

    // A finished Start of Combat effect is already in the board captured at the first attack.
    fight.friendly[0].card_id = Some("BG36_620".into());
    let cards = bg_card_db::import(
        br#"[{"id":"BG36_620","dbfId":1,"name":"Boom-in-a-Box","type":"MINION","set":"BATTLEGROUNDS","mechanics":["TAUNT","START_OF_COMBAT"]}]"#
            .as_slice(),
    ).unwrap();
    let finished = super::estimate(&fight, &cards, Settings::default()).unwrap();
    assert!(
        finished
            .coverage_warnings
            .iter()
            .all(|warning| warning.minion != "Boom-in-a-Box"),
        "{:?}",
        finished.coverage_warnings
    );
}

#[test]
fn blood_gem_rally_uses_recorded_stats_and_warns_when_they_are_missing() {
    let mut fight = demo_fight();
    fight.friendly[0].card_id = Some("BG33_886".into());
    fight.friendly[0].attack = Some(1);
    fight.friendly[0].health = Some(1);
    fight.friendly[0].keywords.push("BACON_RALLY".into());
    // Without a combat snapshot, absent BG26_159pe cannot be distinguished from unbuffed gems.
    let snapshot = fight.snapshot.take();
    let unknown = estimate(&fight, &[], Settings::default()).unwrap();
    assert_eq!(unknown.minions_with_unmodeled_effects, 1);
    assert_eq!(unknown.coverage_warnings.len(), 2);
    let warning = &unknown.coverage_warnings[0];
    assert_eq!(warning.side, CombatSide::Friendly);
    assert_eq!(warning.minion, "BG33_886");
    assert!(warning.catalog_entry_missing);
    assert_eq!(warning.unmodeled_effects, ["Rally"]);
    assert!(unknown.coverage_warnings[1].unmodeled_effects.is_empty());
    assert_eq!(unknown.simulation.losses, 1);

    // With a full combat snapshot, absent BG26_159pe means default +1/+1 Blood Gems.
    fight.snapshot = snapshot;
    let base_gem = estimate(&fight, &[], Settings::default()).unwrap();
    assert_eq!(base_gem.minions_with_unmodeled_effects, 0);

    fight.setup.friendly.blood_gem = Some(crate::BloodGem {
        attack: 2,
        health: 3,
    });
    let recorded = estimate(&fight, &[], Settings::default()).unwrap();
    assert_eq!(recorded.minions_with_unmodeled_effects, 0);
    assert_eq!(recorded.simulation.wins, 1);
}

#[test]
fn recorded_rally_respects_the_active_tag_and_flags_unknown_effects() {
    let log = include_str!("../../../examples/combat-demo.log")
        .replace("\r\n", "\n")
        .replace("DEMO_FRIENDLY_MINION", "BG34_604_G")
        .replace(
            "tag=TECH_LEVEL value=4\n",
            concat!(
                "tag=TECH_LEVEL value=4\n",
                "D 10:00:04.0000000 GameState.DebugPrintPower() - tag=BACON_RALLY value=1\n",
            ),
        );
    let decode = |log: &str| {
        let mut tracker = bg_state_engine::Tracker::default();
        for line in log.lines() {
            tracker.ingest(line.as_bytes());
        }
        tracker.snapshot().unwrap().fights.remove(0)
    };

    let active = decode(&log);
    let units = board_minions(&active.friendly, &[], Fighter::default()).unwrap();
    assert!(matches!(
        units[0].stats.rally,
        Some(crate::RallyEffect::GainTargetAttack { multiplier }) if multiplier.get() == 2
    ));
    assert!(units[0].unmodeled_effects.is_empty());

    let silenced = decode(&log.replace("BACON_RALLY value=1", "BACON_RALLY value=0"));
    let units = board_minions(&silenced.friendly, &[], Fighter::default()).unwrap();
    assert!(units[0].stats.rally.is_none());

    let unknown = decode(&log.replace("BG34_604_G", "UNKNOWN_RALLY_MINION"));
    let units = board_minions(&unknown.friendly, &[], Fighter::default()).unwrap();
    assert!(units[0].stats.rally.is_none());
    assert!(!units[0].unmodeled_effects.is_empty());
}

#[cfg(test)]
mod unsupported_tests {
    use super::*;
    use bg_state_engine::{CombatSnapshot, EntityState, SideSnapshot};
    use std::sync::Arc;

    fn entity(id: u32, card: &str) -> EntityState {
        EntityState {
            entity_id: id,
            card_id: Some(card.into()),
            ..EntityState::default()
        }
    }

    fn combat(snapshot: Option<CombatSnapshot>) -> Combat {
        Combat {
            round: 5,
            clock: String::new(),
            expected_opponent_seat: None,
            observed_opponent_seat: None,
            observed_opponent_hero: None,
            observed_ghost: None,
            friendly: Vec::new(),
            opposing: Vec::new(),
            setup: Default::default(),
            observed_damage: None,
            combat_resolved: false,
            lookahead_revision: 0,
            estimated_combat_secs: None,
            snapshot: snapshot.map(Arc::new),
            start: None,
        }
    }

    #[test]
    fn missing_snapshot_is_reported_not_ignored() {
        let effects = unsupported_effects(&combat(None), &[]);
        assert_eq!(effects.len(), 1);
        assert_eq!(effects[0].source, EffectSource::MissingSnapshot);
    }

    #[test]
    fn combat_hero_powers_trinkets_and_enchantments_are_listed() {
        let mut minion = entity(31, "BG36_515");
        minion.enchantments = vec![
            entity(32, "BG27_004e"),
            entity(34, "BG36_MidGameEffect_000t15e"),
            entity(35, "BG36_MidGameEffect_000t16e"),
            // Stats-only buff: already in the logged ATK and HEALTH.
            entity(33, "BG20_GEMe"),
        ];
        let mut player = entity(2, "");
        player.card_id = None;
        player.enchantments = vec![entity(14, "BG25_011pe")];
        let snapshot = CombatSnapshot {
            unassigned_effects: vec![entity(19, "DEMO_UNASSIGNED_EFFECT")],
            friendly: SideSnapshot {
                player: Some(player),
                hero_powers: vec![
                    entity(12, "BG22_HERO_305p"),
                    entity(18, "BG22_HERO_001p_t3"),
                ],
                trinkets: vec![
                    entity(13, "BG35_MagicItem_732"),
                    entity(20, "BG30_MagicItem_700"),
                    entity(16, "BG30_MagicItem_998"),
                ],
                ..SideSnapshot::default()
            },
            opposing: SideSnapshot {
                hero_powers: vec![
                    entity(15, "TB_BaconShop_HP_040"),
                    entity(17, "NOT_A_REAL_CARD"),
                ],
                minions: vec![minion],
                ..SideSnapshot::default()
            },
            ..CombatSnapshot::default()
        };
        let effects = unsupported_effects(&combat(Some(snapshot)), &[]);
        let ids: Vec<_> = effects
            .iter()
            .filter_map(|e| e.card_id.as_deref())
            .collect();
        assert!(ids.contains(&"DEMO_UNASSIGNED_EFFECT"));
        assert!(ids.contains(&"BG22_HERO_305p"), "{ids:?}");
        assert!(ids.contains(&"BG35_MagicItem_732"), "{ids:?}");
        assert!(ids.contains(&"BG27_004e"), "{ids:?}");
        assert!(
            ids.contains(&"NOT_A_REAL_CARD"),
            "unknown cards must be flagged: {ids:?}"
        );
        // Recruit-only cards, stat buffs and modelled counters do not warn.
        for quiet in [
            // Water Invocation finished before the first attack, where the board was captured.
            "BG22_HERO_001p_t3",
            "BG30_MagicItem_700",
            "BG30_MagicItem_998",
            "BG36_MidGameEffect_000t15e",
            "BG36_MidGameEffect_000t16e",
            "TB_BaconShop_HP_040",
            "BG20_GEMe",
            "BG25_011pe",
        ] {
            assert!(!ids.contains(&quiet), "{quiet} should not warn: {ids:?}");
        }
        let ench = effects
            .iter()
            .find(|e| e.card_id.as_deref() == Some("BG27_004e"))
            .unwrap();
        assert_eq!(ench.side, Some(CombatSide::Opposing));
        assert_eq!(ench.source, EffectSource::MinionEnchantment);
        assert!(ench.carrier.is_some());
    }
}

#[cfg(test)]
mod milestone_2b_observed_tests {
    use super::*;
    use bg_state_engine::{
        CombatSnapshot, CombatStart, DuosCombat, EntityState, SideSnapshot, Teammate, Tracker,
    };
    use std::sync::Arc;

    fn entity_with_tags(id: u32, card: &str, tags: &[(&str, &str)]) -> EntityState {
        EntityState {
            entity_id: id,
            card_id: Some(card.into()),
            tags: tags
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
            ..EntityState::default()
        }
    }

    #[test]
    fn wires_new_warband_and_minion_metadata_and_golden_upgrade() {
        let cards = bg_card_db::import(
            br#"[
                {"id":"BG34_402","dbfId":1001,"name":"Burgeoning Whelp","type":"MINION","set":"BATTLEGROUNDS","techLevel":2,"attack":2,"health":2,"races":["DRAGON"],"mechanics":["BATTLECRY","DEATHRATTLE"],"battlegroundsPremiumDbfId":1002},
                {"id":"BG34_402_G","dbfId":1002,"name":"Burgeoning Whelp","type":"MINION","set":"BATTLEGROUNDS","techLevel":2,"attack":4,"health":4,"races":["DRAGON"],"mechanics":["BATTLECRY","DEATHRATTLE"],"battlegroundsNormalDbfId":1001},
                {"id":"BGS_061t","dbfId":1003,"name":"Sky Pirate","type":"MINION","set":"BATTLEGROUNDS","techLevel":1,"attack":1,"health":1,"races":["PIRATE"]},
                {"id":"BG36_205","dbfId":1004,"name":"Fishbait","type":"MINION","set":"BATTLEGROUNDS","techLevel":3,"attack":1,"health":1,"races":["BEAST"],"mechanics":["DEATHRATTLE"]},
                {"id":"BG31_999","dbfId":1005,"name":"Stitched Salvager","type":"MINION","set":"BATTLEGROUNDS","techLevel":5,"attack":16,"health":4,"races":["UNDEAD"],"mechanics":["DEATHRATTLE","START_OF_COMBAT","TRIGGER_VISUAL"],"battlegroundsPremiumDbfId":1006},
                {"id":"BG31_999_G","dbfId":1006,"name":"Stitched Salvager","type":"MINION","set":"BATTLEGROUNDS","techLevel":5,"attack":32,"health":8,"races":["UNDEAD"],"mechanics":["DEATHRATTLE","START_OF_COMBAT","TRIGGER_VISUAL"],"battlegroundsNormalDbfId":1005}
            ]"#
            .as_slice(),
        )
        .unwrap();

        let mut board = vec![
            bg_state_engine::Minion {
                entity_id: 1,
                card_id: Some("BG34_402".into()),
                position: 1,
                attack: Some(7),
                health: Some(9),
                keywords: vec!["DEATHRATTLE".into()],
                golden: Some(false),
                tavern_tier: Some(2),
                enchantments: vec![entity_with_tags(
                    90,
                    "BG20_GEMe2",
                    &[
                        ("TAG_SCRIPT_DATA_NUM_1", "5"),
                        ("TAG_SCRIPT_DATA_NUM_2", "7"),
                    ],
                )],
            },
            bg_state_engine::Minion {
                entity_id: 2,
                card_id: Some("BGS_061t".into()),
                position: 2,
                attack: Some(1),
                health: Some(1),
                keywords: Vec::new(),
                golden: Some(false),
                tavern_tier: Some(1),
                enchantments: Vec::new(),
            },
            bg_state_engine::Minion {
                entity_id: 3,
                card_id: Some("BG36_205".into()),
                position: 3,
                attack: Some(1),
                health: Some(1),
                keywords: vec!["DEATHRATTLE".into()],
                golden: Some(false),
                tavern_tier: Some(3),
                enchantments: Vec::new(),
            },
            bg_state_engine::Minion {
                entity_id: 4,
                card_id: Some("BG31_999".into()),
                position: 4,
                attack: Some(16),
                health: Some(4),
                keywords: vec!["DEATHRATTLE".into()],
                golden: Some(false),
                tavern_tier: Some(5),
                enchantments: vec![entity_with_tags(
                    91,
                    "BG36_MidGameEffect_000t29e",
                    &[("TAG_SCRIPT_DATA_NUM_2", "4")],
                )],
            },
        ];
        let snap_minions = vec![
            EntityState {
                entity_id: 1,
                card_id: Some("BG34_402".into()),
                enchantments: board[0].enchantments.clone(),
                ..EntityState::default()
            },
            EntityState {
                entity_id: 4,
                card_id: Some("BG31_999".into()),
                enchantments: board[3].enchantments.clone(),
                ..EntityState::default()
            },
        ];
        let decoded = super::board_minions_with_carrier(
            &board,
            &cards,
            Fighter::default(),
            None,
            Some(&snap_minions),
        )
        .unwrap();

        let whelp = &decoded[0].stats;
        assert!(!whelp.golden);
        assert_eq!((whelp.base_attack, whelp.base_health), (Some(2), Some(2)));
        assert!(whelp.is_whelp);
        assert!(whelp.has_battlecry);
        assert_eq!(whelp.blood_gem_stats_applied, (5, 7));
        let golden_whelp = whelp.golden_upgrade.as_deref().unwrap();
        assert!(golden_whelp.golden);
        assert_eq!((golden_whelp.attack, golden_whelp.health), (4, 4));
        assert!(golden_whelp.is_whelp && golden_whelp.has_battlecry);

        assert!(decoded[1].stats.is_sky_pirate);
        assert!(decoded[2].stats.is_fishbait);
        assert!(decoded[3].stats.cannot_be_salvaged);

        let snap_side = SideSnapshot {
            minions: snap_minions,
            ..SideSnapshot::default()
        };
        assert_eq!(super::side_deathrattles_triggered(Some(&snap_side)), 4);

        board[0].golden = Some(true);
        board[0].card_id = Some("BG34_402_G".into());
        let golden_decoded =
            super::board_minions_with_carrier(&board[..1], &cards, Fighter::default(), None, None)
                .unwrap();
        assert!(golden_decoded[0].stats.golden);
        assert!(golden_decoded[0].stats.golden_upgrade.is_none());

        let mut fight = demo_fight();
        fight.setup.friendly.automatons_summoned = Some(3);
        fight.setup.friendly.spells_cast_this_game = Some(9);
        fight.setup.friendly.tavern_spells_cast_this_game = Some(6);
        fight.setup.friendly.discards_this_game = Some(2);
        let teammate = Teammate {
            seat: 2,
            friendly: board[..1].to_vec(),
            ..Teammate::default()
        };
        let wb_tm = super::decode_teammate_minions(Some(&teammate), &cards);
        assert_eq!(wb_tm.len(), 1);
        assert!(wb_tm[0].is_whelp);
        let est =
            super::estimate_with_teammate(&fight, Some(&teammate), &cards, Settings::default())
                .unwrap();
        assert_eq!(est.simulation.wins, 1);
    }

    fn demo_cards() -> Vec<bg_card_db::Card> {
        let mk = |id: &str,
                  name: &str,
                  kind: &str,
                  tier: Option<u8>,
                  atk: Option<i32>,
                  hp: Option<i32>| bg_card_db::Card {
            id: id.into(),
            dbf_id: 1,
            name: name.into(),
            kind: kind.into(),
            tier,
            attack: atk,
            health: hp,
            cost: None,
            pool_minion: false,
            pool_spell: false,
            duos_exclusive: false,
            buddy: false,
            hero_dbf_id: None,
            normal_dbf_id: None,
            golden_dbf_id: None,
            races: Vec::new(),
            mechanics: Vec::new(),
        };
        let mut cards = vec![
            mk(
                "DEMO_FRIENDLY_MINION",
                "Friendly Demo",
                "MINION",
                Some(4),
                Some(7),
                Some(4),
            ),
            mk(
                "DEMO_OPPONENT_MINION",
                "Opponent Demo",
                "MINION",
                Some(2),
                Some(2),
                Some(3),
            ),
            {
                let mut card = mk(
                    "BG36_116",
                    "Underrot Spawn",
                    "MINION",
                    Some(2),
                    Some(2),
                    Some(2),
                );
                card.mechanics.push("DEATHRATTLE".into());
                card
            },
            mk(
                "BG22_001t2",
                "Demo Dragon",
                "MINION",
                Some(4),
                Some(7),
                Some(4),
            ),
            mk(
                "BG22_HERO_305t",
                "Onyxian Whelp",
                "MINION",
                Some(1),
                Some(2),
                Some(3),
            ),
            mk(
                "BG31_999",
                "Stitched Salvager",
                "MINION",
                Some(7),
                Some(16),
                Some(4),
            ),
            mk(
                "BG21_HERO_030_Buddy",
                "Piloted Whirl-O-Tron",
                "MINION",
                Some(4),
                Some(4),
                Some(3),
            ),
            mk(
                "BG25_001",
                "Risen Rider",
                "MINION",
                Some(1),
                Some(2),
                Some(1),
            ),
            mk(
                "BG22_HERO_001_Buddy",
                "Spirit Raptor",
                "MINION",
                Some(1),
                Some(3),
                Some(2),
            ),
            mk(
                "BG26_805",
                "Humming Bird",
                "MINION",
                Some(2),
                Some(1),
                Some(4),
            ),
        ];
        cards.sort_by(|a, b| a.id.cmp(&b.id));
        cards
    }

    fn known_demo_fight() -> Combat {
        let mut fight = demo_fight();
        if let Some(snap) = fight.snapshot.as_mut() {
            let s = Arc::make_mut(snap);
            if let Some(hero) = s.friendly.hero.as_mut() {
                hero.card_id = Some("TB_BaconShop_HERO_02".into());
            }
            if let Some(hero) = s.opposing.hero.as_mut() {
                hero.card_id = Some("TB_BaconShop_HERO_02".into());
            }
        }
        fight
    }

    #[test]
    fn hoggy_bank_and_rusty_trident_enchantments_grant_noop_dr_without_warning() {
        let cards = demo_cards();
        let mut fight = known_demo_fight();
        fight.friendly[0].keywords.push("DEATHRATTLE".into());
        fight.friendly[0]
            .enchantments
            .push(entity_with_tags(80, "BG30_MagicItem_411e", &[]));
        fight.opposing[0].keywords.push("DEATHRATTLE".into());
        fight.opposing[0]
            .enchantments
            .push(entity_with_tags(81, "BG30_MagicItem_917e", &[]));
        let mut snap = fight.snapshot.as_ref().unwrap().as_ref().clone();
        snap.friendly.minions[0].enchantments = fight.friendly[0].enchantments.clone();
        snap.opposing.minions[0].enchantments = fight.opposing[0].enchantments.clone();
        fight.snapshot = Some(Arc::new(snap));

        let decoded = super::board_minions(&fight.friendly, &cards, fight.setup.friendly).unwrap();
        assert_eq!(decoded[0].stats.extra_deathrattles.len(), 1);
        assert_eq!(
            decoded[0].stats.extra_deathrattles[0].friendly_effect,
            Some(crate::FriendlyDeathrattle::NoOp)
        );
        assert!(decoded[0].unmodeled_effects.is_empty());

        let est = estimate(&fight, &cards, Settings::default()).unwrap();
        assert_eq!(est.minions_with_unmodeled_effects, 0);
        assert!(
            est.unsupported_effects.is_empty(),
            "{:?}",
            est.unsupported_effects
        );
    }

    #[test]
    fn immediate_attackers_and_lock_and_load_script_target_reconcile_cleanly() {
        let log = "CREATE_GAME
GameEntity EntityID=1
tag=BACON_COMBAT_DAMAGE_CAP_ENABLED value=0
Player EntityID=2 PlayerID=1
tag=HERO_ENTITY value=10
Player EntityID=3 PlayerID=9
tag=HERO_ENTITY value=11
game:GameType=GT_BATTLEGROUNDS
game:PlayerID=1, PlayerName=Local Fixture Player
FULL_ENTITY - Creating ID=10 CardID=BG22_HERO_000
tag=CARDTYPE value=HERO
tag=CONTROLLER value=1
tag=ZONE value=PLAY
tag=PLAYER_TECH_LEVEL value=3
tag=HEALTH value=30
FULL_ENTITY - Creating ID=900 CardID=BG36_116
tag=CARDTYPE value=MINION
tag=CONTROLLER value=9
tag=ZONE value=SETASIDE
tag=ATK value=2
tag=HEALTH value=2
tag=TECH_LEVEL value=2
FULL_ENTITY - Creating ID=13 CardID=BG22_HERO_000p_Alt
tag=CARDTYPE value=HERO_POWER
tag=CONTROLLER value=1
tag=ZONE value=PLAY
tag=CREATOR value=10
tag=TAG_SCRIPT_DATA_NUM_1 value=1
tag=TAG_SCRIPT_DATA_ENT_1 value=900
FULL_ENTITY - Creating ID=30 CardID=BG22_001t2
tag=CARDTYPE value=MINION
tag=CONTROLLER value=1
tag=ZONE value=PLAY
tag=ZONE_POSITION value=1
tag=ATK value=7
tag=HEALTH value=4
tag=TECH_LEVEL value=4
TAG_CHANGE Entity=GameEntity tag=TURN value=1
TAG_CHANGE Entity=GameEntity tag=TURN value=2
TAG_CHANGE Entity=GameEntity tag=STEP value=MAIN_START
FULL_ENTITY - Creating ID=11 CardID=TB_BaconShop_HERO_02
tag=CARDTYPE value=HERO
tag=CONTROLLER value=9
tag=ZONE value=PLAY
tag=PLAYER_TECH_LEVEL value=2
tag=HEALTH value=30
tag=BACON_COMBAT_PHASE_HERO value=1
FULL_ENTITY - Creating ID=31 CardID=BG22_HERO_305t
tag=CARDTYPE value=MINION
tag=CONTROLLER value=9
tag=ZONE value=PLAY
tag=ZONE_POSITION value=1
tag=ATK value=2
tag=HEALTH value=3
tag=TECH_LEVEL value=2
BLOCK_START BlockType=TRIGGER Entity=13 EffectCardId= EffectIndex=0 Target=0 SubOption=-1 TriggerKeyword=TAG_NOT_SET
FULL_ENTITY - Creating ID=50 CardID=BG36_116
tag=CARDTYPE value=MINION
tag=CONTROLLER value=1
tag=ZONE value=PLAY
tag=ZONE_POSITION value=2
tag=ATK value=2
tag=HEALTH value=2
tag=TECH_LEVEL value=2
tag=DEATHRATTLE value=1
tag=COPIED_FROM_ENTITY_ID value=900
BLOCK_START BlockType=ATTACK Entity=50 EffectCardId= Target=0 SubOption=-1
BLOCK_END
BLOCK_END";
        let cards = demo_cards();
        let mut tracker = Tracker::default();
        for line in log.lines() {
            let (method, line) = match line.split_once(':') {
                Some(("game", value)) => ("DebugPrintGame", value),
                _ => ("DebugPrintPower", line),
            };
            tracker.ingest(format!("D 10:01:01.000000 GameState.{method}() - {line}").as_bytes());
        }
        let fight = &tracker.snapshot().unwrap().fights[0];
        assert!(fight.setup.first_attacker_is_immediate);
        assert_eq!(fight.setup.first_attacker_position, Some(2));
        let est = estimate(fight, &cards, Settings::default()).unwrap();
        assert_eq!(est.minions_with_unmodeled_effects, 0);
        assert!(
            est.unsupported_effects.is_empty(),
            "Lock and Load removed target or opener should not warn: {:?}",
            est.unsupported_effects
        );

        let mut tycoon_fight = known_demo_fight();
        let mut extra = tycoon_fight.friendly[0].clone();
        extra.entity_id += 300;
        extra.card_id = Some("BG25_008".into());
        extra.position = 2;
        tycoon_fight.friendly.push(extra);
        tycoon_fight.setup.first_attacker = Some(CombatSide::Friendly);
        tycoon_fight.setup.first_attacker_position = Some(2);
        tycoon_fight.setup.first_attacker_is_immediate = true;
        let tycoon_est = estimate(&tycoon_fight, &cards, Settings::default()).unwrap();
        assert_eq!(tycoon_est.minions_with_unmodeled_effects, 0);
    }

    #[test]
    fn kel_thuzad_ghost_with_frozen_old_god_counter_estimates_without_pre_dead_warning() {
        let mut fight = known_demo_fight();
        fight.observed_ghost = Some(true);
        fight.observed_opponent_hero = Some("TB_BaconShop_HERO_KelThuzad".into());
        fight.setup.opposing.effective_health = Some(0);
        let frozen_deity = entity_with_tags(
            77,
            "BG_OldGod",
            &[
                ("TAG_SCRIPT_DATA_NUM_1", "3"),
                ("TAG_SCRIPT_DATA_NUM_6", "132532"),
                ("TAG_SCRIPT_DATA_NUM_2", "5"),
                ("TAG_SCRIPT_DATA_NUM_3", "5"),
            ],
        );
        let mut frozen_deity = frozen_deity;
        frozen_deity.zone = Some("SECRET".into());

        let mut after = fight.snapshot.as_ref().unwrap().as_ref().clone();
        after.opposing.hero = Some(entity_with_tags(
            11,
            "TB_BaconShop_HERO_KelThuzad",
            &[("BACON_IS_KEL_THUZAD", "1")],
        ));
        after.opposing.other.push(frozen_deity);
        let before = after.clone();
        fight.snapshot = Some(Arc::new(after));
        fight.start = Some(Arc::new(CombatStart {
            clock: String::new(),
            friendly: fight.friendly.clone(),
            opposing: fight.opposing.clone(),
            setup: fight.setup,
            snapshot: Some(Arc::new(before)),
        }));

        assert!(super::is_ghost(&fight));
        let est = estimate(&fight, &[], Settings::default()).unwrap();
        assert!(
            !est.unsupported_effects
                .iter()
                .any(|effect| effect.card_id.as_deref() == Some(super::SECRET_DEITY)),
            "Frozen Kel'Thuzad ghost BG_OldGod should not block gate: {:?}",
            est.unsupported_effects
        );

        let pre_est = super::estimate_from_start(&fight, &[], Settings::default()).unwrap();
        assert!(
            !pre_est
                .unsupported_effects
                .iter()
                .any(|effect| effect.card_id.as_deref() == Some(super::SECRET_DEITY)),
            "{:?}",
            pre_est.unsupported_effects
        );
    }

    #[test]
    fn estimate_from_start_runs_pre_combat_and_flags_unmodeled_soc_trinket() {
        let cards = demo_cards();
        let mut fight = known_demo_fight();
        fight.friendly[0].attack = Some(3);
        fight.friendly[0].health = Some(3);
        fight.opposing[0].attack = Some(5);
        fight.opposing[0].health = Some(4);
        let mut start_snap = CombatSnapshot::default();
        start_snap
            .friendly
            .hero_powers
            .push(entity_with_tags(12, super::WINGMEN, &[]));
        fight.start = Some(Arc::new(CombatStart {
            clock: String::new(),
            friendly: fight.friendly.clone(),
            opposing: fight.opposing.clone(),
            setup: fight.setup,
            snapshot: Some(Arc::new(start_snap.clone())),
        }));

        // Without Wingmen: 3/3 loses to 5/4; with PreCombat Wingmen (+2/+1): 5/4 trades and wins via tier.
        let est = super::estimate_from_start(&fight, &cards, Settings::default()).unwrap();
        assert!(
            est.unsupported_effects.is_empty(),
            "{:?}",
            est.unsupported_effects
        );
        assert_eq!(est.simulation.ties, est.simulation.completed);

        // An unimplemented StartOfCombat trinket (Soul Fermenter BG35_MagicItem_732) must warn in PreCombat.
        let mut soc_snap = start_snap;
        soc_snap
            .friendly
            .trinkets
            .push(entity_with_tags(13, "BG35_MagicItem_732", &[]));
        Arc::make_mut(fight.start.as_mut().unwrap()).snapshot = Some(Arc::new(soc_snap));
        let with_unmodeled_soc =
            super::estimate_from_start(&fight, &cards, Settings::default()).unwrap();
        assert!(
            with_unmodeled_soc
                .unsupported_effects
                .iter()
                .any(|effect| effect.card_id.as_deref() == Some("BG35_MagicItem_732")),
            "{:?}",
            with_unmodeled_soc.unsupported_effects
        );
    }

    #[test]
    fn estimate_duos_simulates_multi_wave_and_flags_missing_reserve() {
        let cards = demo_cards();
        let mut wave1 = known_demo_fight();
        wave1.friendly[0].attack = Some(5);
        wave1.friendly[0].health = Some(5);
        wave1.opposing[0].attack = Some(2);
        wave1.opposing[0].health = Some(2);

        let mut wave2 = known_demo_fight();
        wave2.friendly[0].attack = Some(5);
        wave2.friendly[0].health = Some(3);
        wave2.opposing[0].attack = Some(1);
        wave2.opposing[0].health = Some(1);

        let waves = vec![
            DuosCombat {
                round: 1,
                wave: 1,
                friendly_seat: 1,
                opposing_seat: 3,
                friendly_is_teammate: false,
                combat: wave1.clone(),
            },
            DuosCombat {
                round: 1,
                wave: 2,
                friendly_seat: 1,
                opposing_seat: 4,
                friendly_is_teammate: false,
                combat: wave2,
            },
        ];
        let teammate = Teammate {
            seat: 2,
            tavern_tier: Some(3),
            friendly: wave1.friendly.clone(),
            snapshot: Some(SideSnapshot {
                seat: 2,
                ..SideSnapshot::default()
            }),
            ..Teammate::default()
        };
        let multi =
            super::estimate_duos(&waves, Some(&teammate), &cards, Settings::default()).unwrap();
        assert_eq!(multi.simulation.wins, multi.simulation.completed);
        assert!(
            multi.unsupported_effects.is_empty(),
            "{:?}",
            multi.unsupported_effects
        );

        // Single-wave without teammate or opposing reserve reports unrevealed reserve warbands.
        let single = super::estimate_duos(&waves[..1], None, &cards, Settings::default()).unwrap();
        assert_eq!(
            single
                .unsupported_effects
                .iter()
                .filter(|effect| effect.name == "Reserve warband")
                .count(),
            2
        );
    }

    #[test]
    fn phase_2c1_decodes_elements_salvager_whirling_and_player_counters() {
        let cards = demo_cards();
        let mut fight = known_demo_fight();
        fight.friendly[0].card_id = Some("BG22_HERO_001_Buddy".into());
        fight.friendly[0].keywords.push("DEATHRATTLE".into());
        fight.friendly[0]
            .enchantments
            .push(entity_with_tags(81, "BG22_HERO_001_Buddy_e1", &[]));
        fight.friendly[0]
            .enchantments
            .push(entity_with_tags(82, "BG22_HERO_001_Buddy_e4", &[]));
        let mut snap = fight.snapshot.as_ref().unwrap().as_ref().clone();
        snap.friendly.minions[0].enchantments = fight.friendly[0].enchantments.clone();
        snap.friendly.player = Some(entity_with_tags(2, "", &[]));
        snap.friendly.minions[0].card_id = Some("BG26_805".into());
        fight.snapshot = Some(Arc::new(snap));

        let decoded = super::board_minions(&fight.friendly, &cards, fight.setup.friendly).unwrap();
        assert_eq!(
            decoded[0].stats.remembered_elements,
            crate::BrukanElement::Earth.bit() | crate::BrukanElement::Lightning.bit()
        );

        // Salvager + Whirl-O-Tron Combat.start reconstruction.
        let mut salv_fight = known_demo_fight();
        let mut start_left = salv_fight.friendly[0].clone();
        start_left.entity_id = 500;
        start_left.position = 1;
        start_left.card_id = Some("BG25_001".into());
        start_left.attack = Some(2);
        start_left.health = Some(1);
        start_left.keywords = vec!["DEATHRATTLE".into(), "REBORN".into()];
        let mut start_salv = salv_fight.friendly[0].clone();
        start_salv.entity_id = 501;
        start_salv.position = 2;
        start_salv.card_id = Some("BG31_999".into());
        start_salv.keywords = vec!["DEATHRATTLE".into()];
        let mut live_salv = start_salv.clone();
        live_salv.position = 1;
        salv_fight.friendly = vec![live_salv];
        salv_fight.start = Some(Arc::new(CombatStart {
            clock: String::new(),
            friendly: vec![start_left, start_salv],
            opposing: salv_fight.opposing.clone(),
            setup: salv_fight.setup,
            snapshot: None,
        }));
        let est = estimate(
            &salv_fight,
            &cards,
            Settings {
                iterations: 20,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(est.simulation.wins, est.simulation.completed);
        assert!(est.simulation.completed >= 1);

        // Spirit Raptor TRIGGER_VISUAL is Supported and Lock and Load reports Partial support.
        assert_eq!(
            crate::coverage::mechanic_status_by_id("BG22_HERO_001_Buddy", "TRIGGER_VISUAL"),
            crate::coverage::Status::Supported
        );
        assert_eq!(
            crate::coverage::mechanic_status_by_id("BG22_HERO_001_Buddy_G", "TRIGGER_VISUAL"),
            crate::coverage::Status::Supported
        );
        assert_eq!(
            crate::support::status(
                "BG22_HERO_000p_Alt",
                "HERO_POWER",
                &["START_OF_COMBAT".into(), "TRIGGER_VISUAL".into()],
            )
            .0,
            crate::support::Support::Partial
        );
        // Showy Cyclist TRIGGER_VISUAL, Brann AURA, and final 2 Quest Rewards are Supported.
        for id in ["BG31_925", "BG31_925_G"] {
            assert_eq!(
                crate::coverage::mechanic_status_by_id(id, "TRIGGER_VISUAL"),
                crate::coverage::Status::Supported
            );
        }
        for id in ["BG_LOE_077", "TB_BaconUps_045"] {
            assert_eq!(
                crate::coverage::mechanic_status_by_id(id, "AURA"),
                crate::coverage::Status::Supported
            );
            let mut brann_fight = known_demo_fight();
            brann_fight.friendly[0].card_id = Some(id.into());
            brann_fight.friendly[0].keywords = vec!["AURA".into()];
            let est = estimate(&brann_fight, &[], Settings::default()).unwrap();
            assert_eq!(est.minions_with_unmodeled_effects, 0, "{id}");
        }
        for id in ["BG27_Reward_802", "BG33_Reward_021"] {
            assert!(crate::rules::non_minion_implemented(id), "{id}");
        }

        // Phase 1 snapshot-dependent Broodmother & Soul Fermenter remain Partial,
        // while newly implemented Phase 1 cards/enchantments/secrets are Supported.
        for partial_hp in [
            "BG22_HERO_305p",
            "BG20_HERO_282p",
            "BG22_HERO_000p_Alt",
            "BG23_HERO_201p",
            "TB_BaconShop_HP_069",
        ] {
            assert_eq!(
                crate::support::status(partial_hp, "HERO_POWER", &[]).0,
                crate::support::Support::Partial,
                "{partial_hp}"
            );
        }
        assert_eq!(
            crate::support::status("BG35_MagicItem_732", "BATTLEGROUND_TRINKET", &[]).0,
            crate::support::Support::Partial
        );
        assert!(!crate::rules::non_minion_implemented("BG35_MagicItem_156"));
        for id in [
            "BG30_MagicItem_804",
            "BG28_Reward_501",
            "BG30_MagicItem_418",
            "BG31_Anomaly_112",
            "BG33_Anomaly_005",
            "BG27_Anomaly_575",
            "BG35_MagicItem_820",
            "TB_Bacon_Secrets_01",
            "TB_Bacon_Secrets_02",
            "TB_Bacon_Secrets_04",
            "TB_Bacon_Secrets_05",
            "TB_Bacon_Secrets_07",
            "TB_Bacon_Secrets_08",
            "TB_Bacon_Secrets_10",
            "TB_Bacon_Secrets_12",
            "TB_Bacon_Secrets_15",
            "TB_Bacon_Secrets_15b",
            "BG36_MidGameEffect_000t30e",
            "BG36_MidGameEffect_000t50e",
            "BG36_MidGameEffect_000t3e2",
            "BG36_MidGameEffect_000t5e2",
            "BG36_MidGameEffect_000t80e",
        ] {
            assert!(crate::rules::non_minion_implemented(id), "{id}");
        }
        for (id, mech) in [
            ("BG21_015_G", "TRIGGER_VISUAL"),
            ("BG29_813_G", "TRIGGER_VISUAL"),
            ("BG34_Giant_314_G", "TRIGGER_VISUAL"),
            ("BG32_880", "DEATHRATTLE"),
            ("BG36_104", "DEATHRATTLE"),
            ("BG34_920", "DEATHRATTLE"),
            ("BG34_Giant_330", "DEATHRATTLE"),
            ("BG31_HERO_802pt4", "START_OF_COMBAT"),
            ("BG31_HERO_802pt7", "AVENGE"),
        ] {
            assert_eq!(
                crate::coverage::mechanic_status_by_id(id, mech),
                crate::coverage::Status::Supported,
                "{id}:{mech}"
            );
        }
        // Bonus Phase 2 key entities
        for (id, mech) in [
            ("BG26_350", "DEATHRATTLE"),
            ("BG26_350_G", "DEATHRATTLE"),
            ("BG26_888", "DEATHRATTLE"),
            ("BG26_888_G", "DEATHRATTLE"),
            ("BG34_Giant_031", "DEATHRATTLE"),
            ("BG34_Giant_031_G", "DEATHRATTLE"),
            ("BGFYM_000", "TRIGGER_VISUAL"),
            ("BGFYM_000_G", "TRIGGER_VISUAL"),
            ("BGFYM_011", "DEATHRATTLE"),
            ("BGFYM_011_G", "DEATHRATTLE"),
        ] {
            assert_eq!(
                crate::coverage::mechanic_status_by_id(id, mech),
                crate::coverage::Status::Supported,
                "{id}:{mech}"
            );
        }
        for id in ["BG21_HERO_030pe", "BG_OldGod"] {
            assert!(crate::rules::non_minion_implemented(id), "{id}");
        }

        let cards = demo_cards();
        let mut clean = known_demo_fight();
        assert!(is_partial_opening_only(&clean, &cards));
        clean.start = Some(std::sync::Arc::new(CombatStart {
            clock: String::new(),
            friendly: clean.friendly.clone(),
            opposing: clean.opposing.clone(),
            setup: clean.setup,
            snapshot: clean.snapshot.clone(),
        }));
        assert!(!is_partial_opening_only(&clean, &cards));
        let snap_scenario =
            scenario_from_combat(&clean, &cards, StartMode::FirstAttackSnapshot).unwrap();
        assert_eq!(snap_scenario.friendly.minions.len(), clean.friendly.len());
        assert_eq!(snap_scenario.opponent.minions.len(), clean.opposing.len());
        assert!(scenario_from_combat(&clean, &cards, StartMode::PreCombat).is_ok());

        let mut partial = clean.clone();
        partial.start = None;
        let mut snap = bg_state_engine::CombatSnapshot::default();
        snap.friendly
            .hero_powers
            .push(bg_state_engine::EntityState {
                card_id: Some(crate::rules::hero_powers::FRAGRANT_PHYLACTERY.into()),
                ..Default::default()
            });
        partial.snapshot = Some(std::sync::Arc::new(snap));
        assert!(is_partial_opening_only(&partial, &cards));
    }

    #[test]
    fn lock_and_load_missing_target_warns_once_and_backfill_clears_and_simulates() {
        let cards = demo_cards();
        let mut fight = known_demo_fight();
        fight.opposing = (0..7)
            .map(|idx| {
                let mut m = fight.opposing[0].clone();
                m.entity_id = 300 + idx as u32;
                m.position = idx + 1;
                m.attack = Some(1);
                m.health = Some(1);
                m
            })
            .collect();
        let mut start_snap = fight.snapshot.as_ref().unwrap().as_ref().clone();
        let power = entity_with_tags(
            413,
            super::LOCK_AND_LOAD,
            &[
                ("TAG_SCRIPT_DATA_NUM_1", "1"),
                ("TAG_SCRIPT_DATA_ENT_1", "900"),
            ],
        );
        start_snap.opposing.hero_powers.push(power);
        fight.snapshot = Some(Arc::new(start_snap.clone()));
        fight.start = Some(Arc::new(CombatStart {
            clock: String::new(),
            friendly: fight.friendly.clone(),
            opposing: fight.opposing.clone(),
            setup: fight.setup,
            snapshot: Some(Arc::new(start_snap)),
        }));

        // Missing stored target in PreCombat & FirstAttackSnapshot produces exactly 1 warning.
        let pre_missing = super::estimate_from_start(&fight, &cards, Settings::default()).unwrap();
        assert_eq!(
            pre_missing.unsupported_effects.len(),
            1,
            "{:?}",
            pre_missing.unsupported_effects
        );
        assert_eq!(
            pre_missing.unsupported_effects[0].card_id.as_deref(),
            Some(super::LOCK_AND_LOAD)
        );
        let snap_missing = estimate(&fight, &cards, Settings::default()).unwrap();
        assert_eq!(
            snap_missing.unsupported_effects.len(),
            1,
            "{:?}",
            snap_missing.unsupported_effects
        );
        assert_eq!(
            snap_missing.unsupported_effects[0].card_id.as_deref(),
            Some(super::LOCK_AND_LOAD)
        );

        // Backfilling stored target in `state.other` (even via CREATOR without script_entity) clears warning and simulates.
        let mut backfilled_snap = fight
            .start
            .as_ref()
            .unwrap()
            .snapshot
            .as_ref()
            .unwrap()
            .as_ref()
            .clone();
        let power_mut = &mut backfilled_snap.opposing.hero_powers[0];
        power_mut.tags.remove("TAG_SCRIPT_DATA_ENT_1");
        let mut stored = entity_with_tags(
            900,
            "BG22_001t2",
            &[
                ("ATK", "7"),
                ("HEALTH", "4"),
                ("TECH_LEVEL", "4"),
                ("CREATOR", "413"),
            ],
        );
        stored.card_type = Some("MINION".into());
        stored.zone = Some("SETASIDE".into());
        backfilled_snap.opposing.other.push(stored);
        Arc::make_mut(fight.start.as_mut().unwrap()).snapshot = Some(Arc::new(backfilled_snap));

        let scenario = scenario_from_combat(&fight, &cards, StartMode::PreCombat).unwrap();
        assert_eq!(scenario.opponent.saved_units.len(), 1);
        assert_eq!(
            scenario.opponent.space_queue,
            vec![crate::SpaceSummon::LockAndLoadSaved { saved_idx: 0 }]
        );
        let pre_ok = super::estimate_from_start(
            &fight,
            &cards,
            Settings {
                iterations: 32,
                precision: None,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(
            pre_ok.unsupported_effects.is_empty(),
            "{:?}",
            pre_ok.unsupported_effects
        );
        assert!(pre_ok.simulation.completed >= 1);
    }

    fn demo_cards_with_bassgill() -> Vec<bg_card_db::Card> {
        let mut cards = demo_cards();
        cards.push(bg_card_db::Card {
            id: "BG26_350".into(),
            dbf_id: 99_999,
            name: "Bassgill".into(),
            kind: "MINION".into(),
            tier: Some(4),
            attack: Some(5),
            health: Some(2),
            cost: None,
            pool_minion: false,
            pool_spell: false,
            duos_exclusive: false,
            buddy: false,
            hero_dbf_id: None,
            normal_dbf_id: None,
            golden_dbf_id: None,
            races: vec!["MURLOC".into()],
            mechanics: vec!["DEATHRATTLE".into()],
        });
        cards.sort_by(|a, b| a.id.cmp(&b.id));
        cards
    }

    #[test]
    fn bassgill_clears_warning_when_opponent_hand_backfilled_and_warns_when_hidden() {
        let cards = demo_cards_with_bassgill();

        let mut fight = known_demo_fight();
        fight.friendly[0].attack = Some(3);
        fight.friendly[0].health = Some(6);
        fight.opposing[0].card_id = Some("BG26_350".into());
        fight.opposing[0].attack = Some(5);
        fight.opposing[0].health = Some(2);
        fight.opposing[0].keywords = vec!["DEATHRATTLE".into()];
        fight.opposing[0].tavern_tier = Some(4);

        let mut hand_minion = entity_with_tags(
            910,
            "BG26_350",
            &[("ATK", "10"), ("HEALTH", "10"), ("TECH_LEVEL", "4")],
        );
        hand_minion.card_type = Some("MINION".into());
        hand_minion.zone = Some("HAND".into());

        let mut snap = fight.snapshot.as_ref().unwrap().as_ref().clone();
        snap.opposing.hand.push(hand_minion);
        fight.snapshot = Some(Arc::new(snap.clone()));
        fight.start = Some(Arc::new(CombatStart {
            clock: String::new(),
            friendly: fight.friendly.clone(),
            opposing: fight.opposing.clone(),
            setup: fight.setup,
            snapshot: Some(Arc::new(snap)),
        }));

        let est = super::estimate_from_start(
            &fight,
            &cards,
            Settings {
                iterations: 32,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(
            est.unsupported_effects.is_empty(),
            "{:?}",
            est.unsupported_effects
        );
        assert_eq!(est.simulation.losses, est.simulation.completed);

        // Adding a remaining unrevealed hand card keeps the fight Partial with 1 Bassgill warning.
        let hidden = EntityState {
            entity_id: 911,
            card_id: None,
            zone: Some("HAND".into()),
            ..EntityState::default()
        };
        Arc::make_mut(
            Arc::make_mut(fight.start.as_mut().unwrap())
                .snapshot
                .as_mut()
                .unwrap(),
        )
        .opposing
        .hand
        .push(hidden);
        let partial_est = super::estimate_from_start(
            &fight,
            &cards,
            Settings {
                iterations: 32,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(
            partial_est.unsupported_effects.len(),
            1,
            "{:?}",
            partial_est.unsupported_effects
        );
        assert_eq!(
            partial_est.unsupported_effects[0].card_id.as_deref(),
            Some("BG26_350")
        );
    }

    #[test]
    fn estimate_for_overlay_preserves_pre_combat_and_handles_missing_tier_leniently() {
        let cards = demo_cards_with_bassgill();

        let mut fight = known_demo_fight();
        fight.opposing[0].card_id = Some("BG26_350".into());
        fight.opposing[0].keywords = vec!["DEATHRATTLE".into()];
        let mut snap = fight.snapshot.as_ref().unwrap().as_ref().clone();
        snap.opposing.hand.push(EntityState {
            entity_id: 920,
            card_id: None,
            zone: Some("HAND".into()),
            ..EntityState::default()
        });
        fight.snapshot = Some(Arc::new(snap.clone()));
        fight.start = Some(Arc::new(CombatStart {
            clock: String::new(),
            friendly: fight.friendly.clone(),
            opposing: fight.opposing.clone(),
            setup: fight.setup,
            snapshot: Some(Arc::new(snap)),
        }));

        // Non-opening partial effect is present in both modes -> stay in PreCombat (do not spoil coinflip).
        assert!(!is_partial_opening_only(&fight, &cards));
        let (mode, est) = super::estimate_for_overlay_with_teammate(
            &fight,
            None,
            &cards,
            Settings {
                iterations: 32,
                precision: None,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(mode, StartMode::PreCombat);
        assert_eq!(est.unsupported_effects.len(), 1);
        assert!(est.simulation.completed >= 1);

        // Unknown card missing tier + missing damage cap + missing hero tier/health:
        // strict estimate errors, overlay helper succeeds leniently and marks Partial.
        let mut missing_fight = known_demo_fight();
        missing_fight.friendly[0].card_id = Some("UNKNOWN_MISSING_TIER_CARD".into());
        missing_fight.friendly[0].tavern_tier = None;
        missing_fight.setup.damage_cap = None;
        missing_fight.setup.friendly.tavern_tier = None;
        missing_fight.setup.friendly.effective_health = None;
        assert!(estimate(&missing_fight, &[], Settings::default()).is_err());

        let (mode, lenient_est) = super::estimate_for_overlay_with_teammate(
            &missing_fight,
            None,
            &[],
            Settings {
                iterations: 32,
                precision: None,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(mode, StartMode::FirstAttackSnapshot);
        assert!(lenient_est.simulation.completed >= 1);
        assert!(!lenient_est.unsupported_effects.is_empty());
    }

    #[test]
    fn frostwolf_fervor_queues_space_summon_with_activated_tag_and_skips_when_spent() {
        let cards = demo_cards();
        let mut fight = known_demo_fight();
        let base_fighter = fight.opposing[0].clone();
        let mut snap = fight.snapshot.as_ref().unwrap().as_ref().clone();
        let base_entity = snap.opposing.minions[0].clone();
        for pos in 2..=7_u8 {
            let eid = 600 + u32::from(pos);
            let mut m = base_fighter.clone();
            m.entity_id = eid;
            m.position = pos;
            fight.opposing.push(m);
            let mut ent = base_entity.clone();
            ent.entity_id = eid;
            ent.tags.insert("ENTITY_ID".into(), eid.to_string());
            ent.tags.insert("ZONE_POSITION".into(), pos.to_string());
            snap.opposing.minions.push(ent);
        }
        // Simulated shop-cloned combat minions always carry COPIED_FROM_ENTITY_ID in real logs.
        for (idx, minion) in snap.opposing.minions.iter_mut().enumerate() {
            minion
                .tags
                .insert("COPIED_FROM_ENTITY_ID".into(), (500 + idx).to_string());
        }
        let mut power = entity_with_tags(
            701,
            "BG22_HERO_002p",
            &[
                ("2029", "7"),
                ("BACON_HERO_POWER_ACTIVATED", "1"),
                ("TAG_SCRIPT_DATA_NUM_1", "1"),
            ],
        );
        power.card_type = Some("HERO_POWER".into());
        snap.opposing.hero_powers.push(power);
        fight.snapshot = Some(Arc::new(snap));

        let scenario =
            scenario_from_combat(&fight, &cards, StartMode::FirstAttackSnapshot).unwrap();
        assert_eq!(
            scenario.opponent.space_queue,
            vec![crate::SpaceSummon::HighestStatCopy { by_health: false }]
        );

        // Pre-Turn-7 (e.g. Round 2) must stay locked even when ACTIVATED=1 and NUM_1=1.
        let mut early_snap = fight.snapshot.as_ref().unwrap().as_ref().clone();
        early_snap.opposing.hero_powers[0]
            .tags
            .insert("2029".into(), "2".into());
        early_snap.opposing.hero_powers[0]
            .tags
            .insert("4984".into(), "0".into());
        fight.snapshot = Some(Arc::new(early_snap.clone()));
        fight.start = Some(Arc::new(CombatStart {
            clock: String::new(),
            friendly: fight.friendly.clone(),
            opposing: fight.opposing.clone(),
            setup: fight.setup,
            snapshot: Some(Arc::new(early_snap)),
        }));
        let early = scenario_from_combat(&fight, &cards, StartMode::FirstAttackSnapshot).unwrap();
        assert!(early.opponent.space_queue.is_empty());
        let early_pre = scenario_from_combat(&fight, &cards, StartMode::PreCombat).unwrap();
        assert!(
            early_pre
                .opponent
                .effects
                .start_effects
                .iter()
                .flatten()
                .next()
                .is_none()
        );
        fight.start = None;

        // Restore Turn 7 for remaining checks.
        let mut t7_snap = fight.snapshot.as_ref().unwrap().as_ref().clone();
        t7_snap.opposing.hero_powers[0]
            .tags
            .insert("2029".into(), "7".into());
        fight.snapshot = Some(Arc::new(t7_snap));

        // Once TAG_SCRIPT_DATA_NUM_1 hits 0 (or CREATOR matches power.entity_id), do not double-queue.
        let mut spent_snap = fight.snapshot.as_ref().unwrap().as_ref().clone();
        spent_snap.opposing.hero_powers[0]
            .tags
            .insert("TAG_SCRIPT_DATA_NUM_1".into(), "0".into());
        fight.snapshot = Some(Arc::new(spent_snap));
        let spent = scenario_from_combat(&fight, &cards, StartMode::FirstAttackSnapshot).unwrap();
        assert!(spent.opponent.space_queue.is_empty());

        // Locked hero power with remaining turn countdown (ACTIVATED absent, NUM_1=2) also stays disabled.
        let mut locked_snap = fight.snapshot.as_ref().unwrap().as_ref().clone();
        locked_snap.opposing.hero_powers[0]
            .tags
            .remove("BACON_HERO_POWER_ACTIVATED");
        locked_snap.opposing.hero_powers[0]
            .tags
            .insert("TAG_SCRIPT_DATA_NUM_1".into(), "2".into());
        fight.snapshot = Some(Arc::new(locked_snap));
        let locked = scenario_from_combat(&fight, &cards, StartMode::FirstAttackSnapshot).unwrap();
        assert!(locked.opponent.space_queue.is_empty());
    }

    #[test]
    fn diremuck_simulates_revealed_murloc_with_hidden_hand_and_rewrites_hidden_detail() {
        let cards = demo_cards_with_bassgill();
        let mut fight = known_demo_fight();
        let mut snap = fight.snapshot.as_ref().unwrap().as_ref().clone();
        let mut ench = entity_with_tags(720, "BG27_556pe", &[("TAG_SCRIPT_DATA_NUM_1", "1")]);
        ench.card_type = Some("ENCHANTMENT".into());
        snap.opposing.other.push(ench);
        snap.opposing.hand.push(EntityState {
            entity_id: 721,
            card_id: None,
            zone: Some("HAND".into()),
            ..EntityState::default()
        });
        fight.snapshot = Some(Arc::new(snap));

        // 1. Only hidden hand cards -> keeps warning with clear "Opponent hand cards are hidden" message.
        let est_hidden = super::estimate(
            &fight,
            &cards,
            Settings {
                iterations: 16,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(est_hidden.unsupported_effects.len(), 1);
        assert_eq!(
            est_hidden.unsupported_effects[0].card_id.as_deref(),
            Some("BG27_556pe")
        );
        assert_eq!(
            est_hidden.unsupported_effects[0].detail,
            "Opponent hand cards are hidden"
        );

        // 2. Revealed Murloc + another still-hidden non-Murloc hand card -> simulates Murloc and clears warning.
        let mut snap2 = fight.snapshot.as_ref().unwrap().as_ref().clone();
        let mut murloc = entity_with_tags(
            722,
            "BG26_350",
            &[("ATK", "90"), ("HEALTH", "87"), ("TECH_LEVEL", "4")],
        );
        murloc.card_type = Some("MINION".into());
        murloc.zone = Some("HAND".into());
        snap2.opposing.hand.push(murloc);
        fight.snapshot = Some(Arc::new(snap2));

        let scenario2 =
            scenario_from_combat(&fight, &cards, StartMode::FirstAttackSnapshot).unwrap();
        assert_eq!(scenario2.opponent.effects.diremuck_summons, 1);
        assert_eq!(scenario2.opponent.hand.len(), 1);
        let est_rev = super::estimate(
            &fight,
            &cards,
            Settings {
                iterations: 16,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(
            est_rev.unsupported_effects.is_empty(),
            "{:?}",
            est_rev.unsupported_effects
        );
    }

    #[test]
    fn enchantment_rally_dmf_004t5e_and_dark_paradox_golem_clear_false_partials() {
        let mut cards = demo_cards();
        cards.push(bg_card_db::Card {
            id: "BG36_360t9".into(),
            dbf_id: 134_716,
            name: "Dark Paradox".into(),
            kind: "MINION".into(),
            tier: Some(4),
            attack: Some(10),
            health: Some(2),
            cost: None,
            pool_minion: false,
            pool_spell: false,
            duos_exclusive: false,
            buddy: false,
            hero_dbf_id: None,
            normal_dbf_id: None,
            golden_dbf_id: None,
            races: vec![],
            mechanics: vec!["DEATHRATTLE".into()],
        });
        cards.push(bg_card_db::Card {
            id: "BG36_360_Gt9".into(),
            dbf_id: 134_717,
            name: "Dark Paradox".into(),
            kind: "MINION".into(),
            tier: Some(4),
            attack: Some(20),
            health: Some(4),
            cost: None,
            pool_minion: false,
            pool_spell: false,
            duos_exclusive: false,
            buddy: false,
            hero_dbf_id: None,
            normal_dbf_id: None,
            golden_dbf_id: None,
            races: vec![],
            mechanics: vec!["DEATHRATTLE".into()],
        });
        cards.sort_by(|a, b| a.id.cmp(&b.id));

        let mut fight = known_demo_fight();
        fight.friendly[0].attack = Some(5);
        fight.friendly[0].health = Some(5);
        fight.opposing[0].card_id = Some("BG36_360t9".into());
        fight.opposing[0].attack = Some(10);
        fight.opposing[0].health = Some(2);
        fight.opposing[0].keywords = vec!["DEATHRATTLE".into(), "BACON_RALLY".into()];

        let mut snap = fight.snapshot.as_ref().unwrap().as_ref().clone();
        snap.opposing.minions[0]
            .tags
            .insert("BACON_RALLY".into(), "1".into());
        let mut rally_ench = entity_with_tags(801, "BG36_MidGameEffect_000t3e2", &[]);
        rally_ench.card_type = Some("ENCHANTMENT".into());
        snap.opposing.minions[0].enchantments.push(rally_ench);
        let mut dmf_ench = entity_with_tags(802, "DMF_004t5e", &[]);
        dmf_ench.card_type = Some("ENCHANTMENT".into());
        snap.opposing.minions[0].enchantments.push(dmf_ench);
        fight.snapshot = Some(Arc::new(snap));

        let est = super::estimate(
            &fight,
            &cards,
            Settings {
                iterations: 16,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(
            est.unsupported_effects.is_empty(),
            "{:?}",
            est.unsupported_effects
        );
        // 10/2 Dark Paradox trades into 5/5 then summons a 10/2 Golem to win 100%.
        assert_eq!(est.simulation.losses, est.simulation.completed);

        assert_eq!(
            crate::support::status("BG36_360_Gt9", "MINION", &["DEATHRATTLE".into()]).0,
            crate::support::Support::Implemented
        );
    }

    #[test]
    fn enchantment_keywords_do_not_inherit_on_reborn() {
        let mut cards = demo_cards();
        cards.push(bg_card_db::Card {
            id: "BG36_640_G".into(),
            dbf_id: 133_330,
            name: "Gatekeeper Amalgam".into(),
            kind: "MINION".into(),
            tier: Some(6),
            attack: Some(12),
            health: Some(12),
            cost: None,
            pool_minion: false,
            pool_spell: false,
            duos_exclusive: false,
            buddy: false,
            hero_dbf_id: None,
            normal_dbf_id: None,
            golden_dbf_id: None,
            races: vec!["ALL".into()],
            mechanics: vec![],
        });
        cards.push(bg_card_db::Card {
            id: "BG_DIVINE_INNATE".into(),
            dbf_id: 999_001,
            name: "Printed Shield".into(),
            kind: "MINION".into(),
            tier: Some(3),
            attack: Some(5),
            health: Some(5),
            cost: None,
            pool_minion: false,
            pool_spell: false,
            duos_exclusive: false,
            buddy: false,
            hero_dbf_id: None,
            normal_dbf_id: None,
            golden_dbf_id: None,
            races: vec![],
            mechanics: vec!["DIVINE_SHIELD".into()],
        });
        cards.sort_by(|a, b| a.id.cmp(&b.id));

        let mut fight = known_demo_fight();
        fight.friendly[0].card_id = Some("BG_DIVINE_INNATE".into());
        fight.friendly[0].attack = Some(5);
        fight.friendly[0].health = Some(5);
        fight.friendly[0].keywords = vec!["DIVINE_SHIELD".into(), "REBORN".into()];

        fight.opposing[0].card_id = Some("BG36_640_G".into());
        fight.opposing[0].attack = Some(10);
        fight.opposing[0].health = Some(2);
        fight.opposing[0].keywords = vec![
            "REBORN".into(),
            "TAUNT".into(),
            "DIVINE_SHIELD".into(),
            "VENOMOUS".into(),
            "WINDFURY".into(),
            "STEALTH".into(),
        ];

        let decoded_fr = board_minions(&fight.friendly, &cards, fight.setup.friendly).unwrap();
        assert_eq!(
            decoded_fr[0].stats.keywords,
            vec![Keyword::DivineShield, Keyword::Reborn]
        );
        assert!(decoded_fr[0].stats.temporary_keywords.is_empty());

        let decoded_opp = board_minions(&fight.opposing, &cards, fight.setup.opposing).unwrap();
        assert_eq!(decoded_opp[0].stats.keywords, vec![Keyword::Reborn]);
        assert_eq!(
            decoded_opp[0].stats.temporary_keywords,
            vec![
                Keyword::Taunt,
                Keyword::DivineShield,
                Keyword::Venomous,
                Keyword::Windfury,
                Keyword::Stealth,
            ]
        );

        // Give friendly [2/2, 2/14] vs opposing [1/1 BG36_640_G (REBORN, TAUNT, DIVINE_SHIELD, VENOMOUS)].
        // Friendly [2/2] pops DS and dies to Venomous; opposing 1/1 hits 2/14 (now 2/13) and Reborns as 12/1.
        // Because DS and Venomous are temporary keywords, 2/13 kills 12/1 and survives at 2/1 (100% win).
        let mut fight2 = known_demo_fight();
        let mut f2_second = fight2.friendly[0].clone();
        f2_second.entity_id += 100;
        f2_second.position = 2;
        fight2.friendly[0].attack = Some(2);
        fight2.friendly[0].health = Some(2);
        fight2.friendly[0].keywords.clear();
        f2_second.card_id = Some("BG36_640_G".into());
        f2_second.attack = Some(2);
        f2_second.health = Some(14);
        f2_second.keywords.clear();
        fight2.friendly.push(f2_second);
        fight2.opposing[0].card_id = Some("BG36_640_G".into());
        fight2.opposing[0].attack = Some(1);
        fight2.opposing[0].health = Some(1);
        fight2.opposing[0].keywords = vec![
            "REBORN".into(),
            "TAUNT".into(),
            "DIVINE_SHIELD".into(),
            "VENOMOUS".into(),
        ];
        fight2.snapshot = None;
        fight2.start = None;
        let scen = scenario_from_combat(&fight2, &cards, StartMode::FirstAttackSnapshot).unwrap();
        let sim = crate::simulate_solo(
            &scen,
            Settings::default(),
            Some(0),
            StartMode::FirstAttackSnapshot,
        )
        .unwrap();
        assert_eq!(sim.wins, sim.completed);
    }

    #[test]
    fn estimate_for_overlay_does_not_spoil_coinflip_in_snapshot_fallback() {
        let cards = demo_cards();
        let mut fight = known_demo_fight();
        fight.start = None;
        fight.setup.first_attacker = Some(CombatSide::Opposing);
        fight.setup.first_attacker_is_immediate = false;
        fight.friendly[0].attack = Some(5);
        fight.friendly[0].health = Some(5);
        fight.opposing[0].attack = Some(5);
        fight.opposing[0].health = Some(5);

        let (mode, est) = super::estimate_for_overlay_with_teammate(
            &fight,
            None,
            &cards,
            Settings {
                iterations: 64,
                precision: None,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(mode, StartMode::FirstAttackSnapshot);
        assert!(est.simulation.first_attacker.total() > 0);
        assert!(est.simulation.second_attacker.total() > 0);
    }

    #[test]
    fn midgame_soc_enchantments_secrets_and_timewarped_cards_clear_partial_warnings() {
        let cards = bg_card_db::import(
            br#"[
                {"id":"BG34_Giant_680","dbfId":2001,"name":"Timewarped Collector","type":"MINION","set":"BATTLEGROUNDS","techLevel":5,"attack":12,"health":12,"races":["PIRATE"],"mechanics":["BACON_RALLY","START_OF_COMBAT"]},
                {"id":"BG34_PreMadeChamp_020","dbfId":2002,"name":"Timewarped Duskmaw","type":"MINION","set":"BATTLEGROUNDS","techLevel":5,"attack":6,"health":14,"races":["DRAGON"],"mechanics":["AVENGE"]},
                {"id":"BG34_Giant_064","dbfId":2003,"name":"Timewarped Whelp Smuggler","type":"MINION","set":"BATTLEGROUNDS","techLevel":3,"attack":3,"health":8,"races":["DRAGON"],"mechanics":["TRIGGER_VISUAL"]}
            ]"#
            .as_slice(),
        )
        .unwrap();
        for id in ["BG34_Giant_680", "BG34_PreMadeChamp_020", "BG34_Giant_064"] {
            let card = cards.iter().find(|c| c.id == id).unwrap();
            let (st, reason) = crate::support::status(&card.id, &card.kind, &card.mechanics);
            assert_eq!(st, crate::support::Support::Implemented, "{id}: {reason}");
        }

        let mut fight = demo_fight();
        fight.start = None;
        fight.setup.friendly.blood_gem = Some(crate::BloodGem {
            attack: 1,
            health: 1,
        });
        fight.setup.opposing.blood_gem = Some(crate::BloodGem {
            attack: 1,
            health: 1,
        });
        fight.friendly = vec![
            bg_state_engine::Minion {
                entity_id: 1,
                card_id: Some("BG34_Giant_680".into()),
                position: 1,
                attack: Some(12),
                health: Some(12),
                keywords: vec!["BACON_RALLY".into()],
                golden: Some(false),
                tavern_tier: Some(5),
                enchantments: vec![
                    entity_with_tags(101, "BG36_MidGameEffect_000t89e", &[]),
                    entity_with_tags(102, "BG36_MidGameEffect_000t71e", &[]),
                ],
            },
            bg_state_engine::Minion {
                entity_id: 2,
                card_id: Some("BG34_PreMadeChamp_020".into()),
                position: 2,
                attack: Some(6),
                health: Some(14),
                keywords: vec!["AVENGE".into()],
                golden: Some(false),
                tavern_tier: Some(5),
                enchantments: vec![
                    entity_with_tags(103, "BG36_MidGameEffect_000t16e", &[]),
                    entity_with_tags(104, "BG36_MidGameEffect_000t9e2", &[]),
                ],
            },
            bg_state_engine::Minion {
                entity_id: 3,
                card_id: Some("BG34_Giant_064".into()),
                position: 3,
                attack: Some(3),
                health: Some(8),
                keywords: Vec::new(),
                golden: Some(false),
                tavern_tier: Some(3),
                enchantments: vec![
                    entity_with_tags(105, "BG36_MidGameEffect_000t90e", &[]),
                    entity_with_tags(106, "BG36_MidGameEffect_000t7e2", &[]),
                    entity_with_tags(107, "BG36_MidGameEffect_000t81e", &[]),
                ],
            },
        ];
        fight.opposing = vec![bg_state_engine::Minion {
            entity_id: 4,
            card_id: Some("BG34_Giant_680".into()),
            position: 1,
            attack: Some(12),
            health: Some(12),
            keywords: vec!["BACON_RALLY".into()],
            golden: Some(false),
            tavern_tier: Some(5),
            enchantments: Vec::new(),
        }];
        let mut snap = bg_state_engine::CombatSnapshot::default();
        snap.friendly.minions = fight
            .friendly
            .iter()
            .map(|m| {
                let mut ent = entity_with_tags(m.entity_id, m.card_id.as_deref().unwrap(), &[]);
                ent.enchantments = m.enchantments.clone();
                ent
            })
            .collect();
        snap.opposing.minions = fight
            .opposing
            .iter()
            .map(|m| entity_with_tags(m.entity_id, m.card_id.as_deref().unwrap(), &[]))
            .collect();
        let mut sec11 = entity_with_tags(201, "TB_Bacon_Secrets_11", &[]);
        sec11.zone = Some("SECRET".into());
        let mut sec14 = entity_with_tags(202, "TB_Bacon_Secrets_14", &[]);
        sec14.zone = Some("SECRET".into());
        snap.friendly.other.push(sec11);
        snap.friendly.other.push(sec14);
        fight.snapshot = Some(Arc::new(snap));

        let (_, est) = super::estimate_for_overlay_with_teammate(
            &fight,
            None,
            &cards,
            Settings {
                iterations: 32,
                precision: None,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(
            est.unsupported_effects.is_empty(),
            "Expected zero unsupported warnings (FirstAttackSnapshot), got: {:?}",
            est.unsupported_effects
        );

        fight.start = Some(Arc::new(CombatStart {
            clock: String::new(),
            friendly: fight.friendly.clone(),
            opposing: fight.opposing.clone(),
            setup: fight.setup,
            snapshot: fight.snapshot.clone(),
        }));
        let pre_est = super::estimate_from_start(
            &fight,
            &cards,
            Settings {
                iterations: 32,
                precision: None,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(
            pre_est.unsupported_effects.is_empty(),
            "Expected zero unsupported warnings (PreCombat), got: {:?}",
            pre_est.unsupported_effects
        );
    }

    #[test]
    fn exhausted_soc_deity_in_first_attack_snapshot_is_not_reused_from_precombat() {
        let cards = demo_cards();
        let mut fight = known_demo_fight();
        let mut before = CombatSnapshot::default();
        let mut active = entity_with_tags(
            88,
            "BG_OldGod",
            &[
                ("TAG_SCRIPT_DATA_NUM_1", "4"),
                ("TAG_SCRIPT_DATA_NUM_6", "130610"),
                ("BACON_EVOLUTION_CARD_OVERWRITE_ATK", "20"),
                ("BACON_EVOLUTION_CARD_OVERWRITE_HEALTH", "20"),
            ],
        );
        active.zone = Some("SECRET".into());
        before.friendly.other.push(active);

        let mut after = fight.snapshot.as_ref().unwrap().as_ref().clone();
        let mut exhausted = entity_with_tags(
            88,
            "BG_OldGod",
            &[
                ("TAG_SCRIPT_DATA_NUM_1", "0"),
                ("TAG_SCRIPT_DATA_NUM_6", "130610"),
                ("EXHAUSTED", "1"),
            ],
        );
        exhausted.zone = Some("SECRET".into());
        after.friendly.other.push(exhausted);
        fight.snapshot = Some(Arc::new(after));
        fight.start = Some(Arc::new(CombatStart {
            clock: String::new(),
            friendly: fight.friendly.clone(),
            opposing: fight.opposing.clone(),
            setup: fight.setup,
            snapshot: Some(Arc::new(before)),
        }));

        let scenario =
            scenario_from_combat(&fight, &cards, StartMode::FirstAttackSnapshot).unwrap();
        assert!(scenario.friendly.deity.is_none());
    }

    #[test]
    fn foul_egg_deathrattle_summons_undead_chicken() {
        let normal = crate::rules::deathrattle("BG26_RLK_833").expect("Foul Egg DR modeled");
        assert_eq!((normal.count, normal.attack, normal.health), (1, 3, 3));
        assert_eq!(normal.tribes, vec![crate::Tribe::Undead]);

        let golden =
            crate::rules::deathrattle("BG26_RLK_833_G").expect("Golden Foul Egg DR modeled");
        assert_eq!((golden.count, golden.attack, golden.health), (1, 6, 6));
        assert_eq!(golden.tribes, vec![crate::Tribe::Undead]);

        assert_eq!(
            crate::coverage::mechanic_status_by_id("BG26_RLK_833", "DEATHRATTLE"),
            crate::coverage::Status::Supported
        );
    }

    #[test]
    fn broodmother_uses_logged_script_data_num_1_and_clears_warning_when_present() {
        let cards = demo_cards();
        let mut fight = known_demo_fight();
        if let Some(snap) = fight.snapshot.as_mut() {
            let s = Arc::make_mut(snap);
            s.opposing.hero_powers.push(entity_with_tags(
                77,
                "BG22_HERO_305p",
                &[("TAG_SCRIPT_DATA_NUM_1", "6")],
            ));
        }

        let scenario =
            scenario_from_combat(&fight, &cards, StartMode::FirstAttackSnapshot).unwrap();
        assert!(
            scenario
                .opponent
                .effects
                .side_avenges
                .iter()
                .flatten()
                .any(|avenge| {
                    avenge.effect
                        == crate::SideAvengeEffect::SummonAttackingWhelp {
                            attack: 6,
                            health: 6,
                            step_attack: 1,
                            step_health: 1,
                        }
                }),
            "expected Broodmother to scale from TAG_SCRIPT_DATA_NUM_1=6, got: {:?}",
            scenario.opponent.effects.side_avenges
        );

        let est = super::estimate(&fight, &cards, Settings::default()).unwrap();
        assert!(
            est.unsupported_effects.is_empty(),
            "scaled Broodmother should not report partial warnings, got: {:?}",
            est.unsupported_effects
        );

        let mut bare_fight = known_demo_fight();
        if let Some(snap) = bare_fight.snapshot.as_mut() {
            let s = Arc::make_mut(snap);
            s.opposing
                .hero_powers
                .push(entity_with_tags(77, "BG22_HERO_305p", &[]));
        }
        let bare_est = super::estimate(&bare_fight, &cards, Settings::default()).unwrap();
        assert!(
            bare_est
                .unsupported_effects
                .iter()
                .any(|e| e.card_id.as_deref() == Some("BG22_HERO_305p")),
            "bare Broodmother without TAG_SCRIPT_DATA_NUM_1 must keep warning: {:?}",
            bare_est.unsupported_effects
        );
    }

    #[test]
    fn wax_warband_scales_from_script_data_num_3_and_defaults_to_one() {
        let cards = demo_cards();

        let mut scaled_fight = known_demo_fight();
        if let Some(snap) = scaled_fight.snapshot.as_mut() {
            let s = Arc::make_mut(snap);
            s.opposing.hero_powers.push(entity_with_tags(
                1171,
                "TB_BaconShop_HP_037a",
                &[
                    ("TAG_SCRIPT_DATA_NUM_1", "7"),
                    ("TAG_SCRIPT_DATA_NUM_2", "0"),
                    ("TAG_SCRIPT_DATA_NUM_3", "2"),
                ],
            ));
        }
        let scaled =
            scenario_from_combat(&scaled_fight, &cards, StartMode::FirstAttackSnapshot).unwrap();
        assert!(
            scaled
                .opponent
                .effects
                .start_effects
                .iter()
                .flatten()
                .any(|effect| {
                    *effect
                        == crate::SideStartEffect::WaxWarband {
                            attack: 2,
                            health: 2,
                        }
                }),
            "expected upgraded Wax Warband to read TAG_SCRIPT_DATA_NUM_3=2, got: {:?}",
            scaled.opponent.effects.start_effects
        );

        let mut base_fight = known_demo_fight();
        if let Some(snap) = base_fight.snapshot.as_mut() {
            let s = Arc::make_mut(snap);
            s.opposing.hero_powers.push(entity_with_tags(
                1171,
                "TB_BaconShop_HP_037a",
                &[
                    ("TAG_SCRIPT_DATA_NUM_1", "10"),
                    ("TAG_SCRIPT_DATA_NUM_3", "0"),
                ],
            ));
        }
        let base =
            scenario_from_combat(&base_fight, &cards, StartMode::FirstAttackSnapshot).unwrap();
        assert!(
            base.opponent
                .effects
                .start_effects
                .iter()
                .flatten()
                .any(|effect| {
                    *effect
                        == crate::SideStartEffect::WaxWarband {
                            attack: 1,
                            health: 1,
                        }
                }),
            "expected un-upgraded Wax Warband to default to +1/+1, got: {:?}",
            base.opponent.effects.start_effects
        );
    }

    #[test]
    fn lightning_invocation_hits_each_enemy_minion_at_most_once() {
        let mut friendly = crate::Warband {
            tavern_tier: 2,
            hero_health: 48,
            blood_gem: crate::BloodGem {
                attack: 1,
                health: 1,
            },
            ..Default::default()
        };
        friendly.minions.push(crate::Minion {
            attack: 2,
            health: 3,
            tier: 1,
            rally: Some(crate::RallyEffect::PlayBloodGems {
                count: std::num::NonZeroU8::new(1).unwrap(),
                other_minions: false,
            }),
            ..crate::Minion::default()
        });

        let mut opponent = crate::Warband {
            tavern_tier: 2,
            hero_health: 42,
            ..Default::default()
        };
        opponent
            .effects
            .push_start_effect(crate::SideStartEffect::EmbraceTheElements {
                element: crate::BrukanElement::Lightning,
            });
        for _ in 0..2 {
            opponent.minions.push(crate::Minion {
                attack: 1,
                health: 1,
                tier: 1,
                ..crate::Minion::default()
            });
        }

        let scenario = crate::Scenario {
            friendly,
            opponent,
            damage_cap: Some(5),
        };
        let sim = crate::simulate_with_mode(
            &scenario,
            Settings {
                iterations: 200,
                seed: 1,
                time_budget: None,
                precision: None,
            },
            StartMode::PreCombat,
        )
        .unwrap();
        // Lightning hits the lone 2/3 Tusked Camper once (2/3 -> 2/2), Alleycat trades to 2/1,
        // then Camper's Rally buffs it to 3/2 before hitting Tabbycat -> 100% Win (+3).
        assert_eq!(sim.wins, sim.completed, "expected 100% win, got: {sim:?}");
        assert_eq!(sim.damage.minimum, Some(3));
        assert_eq!(sim.damage.maximum, Some(3));
    }

    #[test]
    fn stormpike_strength_stays_locked_before_turn_7_even_with_activated_tag() {
        let cards = demo_cards();
        let mut fight = known_demo_fight();
        fight.friendly[0].attack = Some(2);
        fight.friendly[0].health = Some(2);
        fight.friendly[0].keywords = vec!["VENOMOUS".into()];
        fight.opposing[0].attack = Some(2);
        fight.opposing[0].health = Some(3);
        let mut start_snap = fight.snapshot.as_ref().unwrap().as_ref().clone();
        let mut power = entity_with_tags(
            811,
            "BG22_HERO_003p",
            &[
                ("1037", "5"),
                ("2029", "2"),
                ("4984", "0"),
                ("BACON_HERO_POWER_ACTIVATED", "1"),
                ("TAG_SCRIPT_DATA_NUM_1", "1"),
            ],
        );
        power.card_type = Some("HERO_POWER".into());
        start_snap.opposing.hero_powers.push(power);
        fight.snapshot = Some(Arc::new(start_snap.clone()));
        fight.start = Some(Arc::new(CombatStart {
            clock: String::new(),
            friendly: fight.friendly.clone(),
            opposing: fight.opposing.clone(),
            setup: fight.setup,
            snapshot: Some(Arc::new(start_snap)),
        }));

        let scenario = scenario_from_combat(&fight, &cards, StartMode::PreCombat).unwrap();
        assert!(
            scenario
                .opponent
                .effects
                .start_effects
                .iter()
                .flatten()
                .all(|e| !matches!(e, crate::SideStartEffect::QueueSpaceSummon { .. })),
            "Stormpike Strength on Turn 2 must stay locked: {:?}",
            scenario.opponent.effects.start_effects
        );
        let est = super::estimate_from_start(&fight, &cards, Settings::default()).unwrap();
        assert_eq!(est.simulation.ties, est.simulation.completed);
    }

    #[test]
    fn putricide_creation_icc_828e_clears_for_keyword_stitch_and_warns_for_combat_stitch() {
        let mut cards = demo_cards();
        let mk_card =
            |id: &str, dbf_id: u32, name: &str, races: Vec<String>, mechanics: Vec<String>| {
                bg_card_db::Card {
                    id: id.into(),
                    dbf_id,
                    name: name.into(),
                    kind: "MINION".into(),
                    tier: Some(3),
                    attack: Some(1),
                    health: Some(2),
                    cost: None,
                    pool_minion: false,
                    pool_spell: false,
                    duos_exclusive: false,
                    buddy: false,
                    hero_dbf_id: None,
                    normal_dbf_id: None,
                    golden_dbf_id: None,
                    races,
                    mechanics,
                }
            };
        cards.push(mk_card(
            "BG26_RLK_833",
            99_116,
            "Foul Egg",
            vec!["UNDEAD".into()],
            vec!["DEATHRATTLE".into()],
        ));
        cards.push(mk_card(
            "BG_ULD_275",
            99_524,
            "Bone Wraith",
            vec!["UNDEAD".into()],
            vec!["REBORN".into(), "TAUNT".into()],
        ));
        cards.push(mk_card(
            "BG25_010",
            99_525,
            "Handless Forsaken",
            vec!["UNDEAD".into()],
            vec!["DEATHRATTLE".into()],
        ));
        cards.sort_by(|a, b| a.id.cmp(&b.id));

        let build_putricide_fight = |ench_tags: &[(&str, &str)]| {
            let mut fight = known_demo_fight();
            let ench = entity_with_tags(22, "ICC_828e", ench_tags);
            fight.opposing = vec![bg_state_engine::Minion {
                entity_id: 21,
                card_id: Some("BG26_RLK_833".into()),
                position: 1,
                attack: Some(2),
                health: Some(7),
                keywords: vec!["DEATHRATTLE".into(), "REBORN".into(), "TAUNT".into()],
                golden: Some(false),
                tavern_tier: Some(3),
                enchantments: vec![ench.clone()],
            }];
            if let Some(snap) = fight.snapshot.as_mut() {
                let s = Arc::make_mut(snap);
                s.opposing.minions = vec![bg_state_engine::EntityState {
                    entity_id: 21,
                    card_id: Some("BG26_RLK_833".into()),
                    enchantments: vec![ench],
                    ..Default::default()
                }];
            }
            fight
        };

        let keyword_fight = build_putricide_fight(&[
            ("MODULAR_ENTITY_PART_1", "99524"),
            ("MODULAR_ENTITY_PART_2", "99116"),
        ]);
        let kw_est = super::estimate(&keyword_fight, &cards, Settings::default()).unwrap();
        assert!(
            kw_est.unsupported_effects.is_empty(),
            "Foul Egg + Bone Wraith stitch should clear cleanly, got: {:?}",
            kw_est.unsupported_effects
        );

        let dr_fight = build_putricide_fight(&[
            ("MODULAR_ENTITY_PART_1", "99525"),
            ("MODULAR_ENTITY_PART_2", "99116"),
        ]);
        let dr_est = super::estimate(&dr_fight, &cards, Settings::default()).unwrap();
        let icc_warn = dr_est
            .unsupported_effects
            .iter()
            .find(|e| e.card_id.as_deref() == Some("ICC_828e"))
            .expect("second Deathrattle stitched via ICC_828e must keep warning");
        assert_eq!(icc_warn.name, "Putricide's Creation");
        assert!(
            icc_warn.detail.contains("Handless Forsaken"),
            "expected Handless Forsaken in detail, got: {}",
            icc_warn.detail
        );
    }

    #[test]
    fn safety_patch_and_eleventh_hour_prevent_lethal_only_while_secret_is_active() {
        let cards = demo_cards();

        let lethal_board =
            |with_secret: Option<&str>, with_trinket: Option<&str>, anomaly: Option<&str>| {
                let mut fight = known_demo_fight();
                fight.setup.friendly.effective_health = Some(5);
                fight.setup.friendly.tavern_tier = Some(5);
                fight.friendly = vec![bg_state_engine::Minion {
                    entity_id: 10,
                    card_id: Some("BG26_805".into()),
                    position: 1,
                    attack: Some(1),
                    health: Some(1),
                    keywords: Vec::new(),
                    golden: Some(false),
                    tavern_tier: Some(1),
                    enchantments: Vec::new(),
                }];
                fight.opposing = vec![bg_state_engine::Minion {
                    entity_id: 20,
                    card_id: Some("BG26_805".into()),
                    position: 1,
                    attack: Some(20),
                    health: Some(20),
                    keywords: Vec::new(),
                    golden: Some(false),
                    tavern_tier: Some(4),
                    enchantments: Vec::new(),
                }];
                if let Some(snap) = fight.snapshot.as_mut() {
                    let s = Arc::make_mut(snap);
                    if let Some(trinket) = with_trinket {
                        s.friendly.trinkets.push(entity_with_tags(31, trinket, &[]));
                    }
                    if let Some(sec_id) = with_secret {
                        let mut sec = entity_with_tags(32, sec_id, &[]);
                        sec.zone = Some("SECRET".into());
                        s.friendly.other.push(sec);
                    }
                    if let Some(anom) = anomaly {
                        s.anomalies.push(entity_with_tags(33, anom, &[]));
                    }
                }
                fight
            };

        // 1. Safety Patch already popped (no Ice Block in SECRET zone) -> DIE must trigger.
        let popped_patch = lethal_board(None, Some("BG35_MagicItem_820"), None);
        let popped_sc =
            scenario_from_combat(&popped_patch, &cards, StartMode::FirstAttackSnapshot).unwrap();
        assert!(!popped_sc.friendly.effects.prevents_lethal);
        let popped_est = super::estimate(&popped_patch, &cards, Settings::default()).unwrap();
        assert!(
            popped_est.unsupported_effects.is_empty(),
            "{:?}",
            popped_est.unsupported_effects
        );
        assert!(
            popped_est.simulation.death > 0,
            "5 HP taking >= 9 damage with popped Ice Block must count deaths"
        );

        // 2. Active Ice Block in SECRET zone -> prevents_lethal = true (0 deaths).
        let active_patch = lethal_board(
            Some("TB_Bacon_Secrets_12"),
            Some("BG35_MagicItem_820"),
            None,
        );
        let active_sc =
            scenario_from_combat(&active_patch, &cards, StartMode::FirstAttackSnapshot).unwrap();
        assert!(active_sc.friendly.effects.prevents_lethal);
        let active_est = super::estimate(&active_patch, &cards, Settings::default()).unwrap();
        assert_eq!(active_est.simulation.death, 0);

        // 3. Eleventh Hour anomaly popped vs active in SECRET zone.
        let popped_anom = lethal_board(None, None, Some("BG27_Anomaly_575"));
        let popped_anom_sc =
            scenario_from_combat(&popped_anom, &cards, StartMode::FirstAttackSnapshot).unwrap();
        assert!(!popped_anom_sc.friendly.effects.prevents_lethal);
        let popped_anom_est = super::estimate(&popped_anom, &cards, Settings::default()).unwrap();
        assert!(popped_anom_est.simulation.death > 0);
        assert!(
            popped_anom_est.unsupported_effects.is_empty(),
            "{:?}",
            popped_anom_est.unsupported_effects
        );

        let active_anom = lethal_board(Some("BG27_Anomaly_575t"), None, Some("BG27_Anomaly_575"));
        let active_anom_sc =
            scenario_from_combat(&active_anom, &cards, StartMode::FirstAttackSnapshot).unwrap();
        assert!(active_anom_sc.friendly.effects.prevents_lethal);
        let active_anom_est = super::estimate(&active_anom, &cards, Settings::default()).unwrap();
        assert_eq!(active_anom_est.simulation.death, 0);
        assert!(
            active_anom_est.unsupported_effects.is_empty(),
            "{:?}",
            active_anom_est.unsupported_effects
        );
    }

    #[test]
    fn simulation_resolved_pct_does_not_double_subtract_indeterminate() {
        let mut sim = Simulation {
            completed: 90,
            indeterminate: 10,
            wins: 54,
            ties: 18,
            losses: 18,
            lethal: 9,
            death: 0,
            exact: false,
            budget_reached: false,
            converged: false,
            win_margin_95_percentage_points: None,
            elapsed_ms: 0.0,
            worst_loss_trial: None,
            worst_loss_damage: None,
            best_win_trial: None,
            best_win_damage: None,
            first_attacker: Default::default(),
            second_attacker: Default::default(),
            friendly_deity_awakened: 0,
            opponent_deity_awakened: 0,
            damage: crate::DamageSummary {
                mean: None,
                minimum: None,
                maximum: None,
                p10: None,
                p90: None,
                distribution: Vec::new(),
            },
        };
        assert_eq!(sim.resolved_trials(), 90);
        assert!((sim.resolved_pct(sim.wins) - 60.0).abs() < 1e-4);
        assert!((sim.resolved_pct(sim.ties) - 20.0).abs() < 1e-4);
        assert!((sim.resolved_pct(sim.losses) - 20.0).abs() < 1e-4);
        assert!((sim.unresolved_pct() - 10.0).abs() < 1e-4);

        sim.completed = 0;
        sim.wins = 0;
        sim.ties = 0;
        sim.losses = 0;
        sim.indeterminate = 10;
        assert_eq!(sim.resolved_pct(0), 0.0);
        assert!((sim.unresolved_pct() - 100.0).abs() < 1e-4);
    }

    #[test]
    fn sanlayn_scribe_warns_when_death_counter_missing_and_clears_when_present() {
        let mut cards = demo_cards();
        cards.push(bg_card_db::Card {
            id: "BGDUO31_208".into(),
            dbf_id: 112_208,
            name: "San'layn Scribe".into(),
            kind: "MINION".into(),
            tier: Some(4),
            attack: Some(2),
            health: Some(4),
            cost: None,
            pool_minion: false,
            pool_spell: false,
            duos_exclusive: true,
            buddy: false,
            hero_dbf_id: None,
            normal_dbf_id: None,
            golden_dbf_id: None,
            races: vec!["UNDEAD".into()],
            mechanics: vec!["AURA".into()],
        });
        cards.sort_by(|a, b| a.id.cmp(&b.id));

        let build_scribe_fight = |deaths: Option<u32>| {
            let mut fight = known_demo_fight();
            fight.friendly = vec![bg_state_engine::Minion {
                entity_id: 10,
                card_id: Some("BGDUO31_208".into()),
                position: 1,
                attack: Some(14),
                health: Some(16),
                keywords: vec!["AURA".into(), "REBORN".into()],
                golden: Some(false),
                tavern_tier: Some(4),
                enchantments: Vec::new(),
            }];
            fight.setup.friendly.sanlayn_scribe_deaths = deaths;
            if let Some(snap) = fight.snapshot.as_mut() {
                let s = Arc::make_mut(snap);
                s.friendly.minions = vec![bg_state_engine::EntityState {
                    entity_id: 10,
                    card_id: Some("BGDUO31_208".into()),
                    ..Default::default()
                }];
                if let Some(n) = deaths {
                    let ench = entity_with_tags(
                        91,
                        "BGDUO31_208pe",
                        &[("TAG_SCRIPT_DATA_NUM_1", &n.to_string())],
                    );
                    if let Some(p) = s.friendly.player.as_mut() {
                        p.enchantments.push(ench);
                    } else {
                        s.friendly.player = Some(bg_state_engine::EntityState {
                            entity_id: 2,
                            enchantments: vec![ench],
                            ..Default::default()
                        });
                    }
                }
            }
            fight
        };

        let missing_est =
            super::estimate(&build_scribe_fight(None), &cards, Settings::default()).unwrap();
        assert!(
            missing_est.unsupported_effects.iter().any(|e| e
                .detail
                .contains("San'layn Scribe death counter unavailable")),
            "expected missing San'layn Scribe counter warning, got: {:?}",
            missing_est.unsupported_effects
        );

        let present_est =
            super::estimate(&build_scribe_fight(Some(3)), &cards, Settings::default()).unwrap();
        assert!(
            present_est.unsupported_effects.is_empty(),
            "known San'layn Scribe counter must clear warning, got: {:?}",
            present_est.unsupported_effects
        );
    }

    #[test]
    fn combat_effects_overflow_sets_flag_and_emits_warning() {
        let mut effects = crate::CombatEffects::default();
        for _ in 0..crate::MAX_SIDE_START_EFFECTS {
            effects.push_start_effect(crate::SideStartEffect::SwattingInsects);
        }
        assert!(!effects.overflowed);
        effects.push_start_effect(crate::SideStartEffect::SwattingInsects);
        assert!(effects.overflowed);

        let mut avenge_eff = crate::CombatEffects::default();
        let sample_avenge = crate::SideAvenge {
            deaths: std::num::NonZeroU8::new(4).unwrap(),
            effect: crate::SideAvengeEffect::TriggerFriendlyBattlecry,
        };
        for _ in 0..6 {
            avenge_eff.push_side_avenge(sample_avenge);
        }
        assert!(!avenge_eff.overflowed);
        avenge_eff.push_side_avenge(sample_avenge);
        assert!(avenge_eff.overflowed);

        let mut sec_eff = crate::CombatEffects::default();
        for _ in 0..5 {
            sec_eff.push_secret(crate::CombatSecret::IceBlock);
        }
        assert!(!sec_eff.overflowed);
        sec_eff.push_secret(crate::CombatSecret::IceBlock);
        assert!(sec_eff.overflowed);

        let cards = demo_cards();
        let mut fight = known_demo_fight();
        if let Some(snap) = fight.snapshot.as_mut() {
            let s = Arc::make_mut(snap);
            for i in 0..7 {
                s.friendly
                    .trinkets
                    .push(entity_with_tags(50 + i, "BG30_MagicItem_545", &[]));
            }
        }
        let est = super::estimate(&fight, &cards, Settings::default()).unwrap();
        assert!(
            est.unsupported_effects
                .iter()
                .any(|e| e.name == "Combat effects capacity"),
            "overflowing side avenges must report Combat effects capacity warning, got: {:?}",
            est.unsupported_effects
        );
    }

    #[test]
    fn observed_partials_cunning_peggy_hummingbird_and_enchanted_sentinel_resolve() {
        let mut cards = demo_cards();
        let mk_card =
            |id: &str, dbf_id: u32, name: &str, races: Vec<String>, mechanics: Vec<String>| {
                bg_card_db::Card {
                    id: id.into(),
                    dbf_id,
                    name: name.into(),
                    kind: "MINION".into(),
                    tier: Some(4),
                    attack: Some(4),
                    health: Some(4),
                    cost: None,
                    pool_minion: false,
                    pool_spell: false,
                    duos_exclusive: false,
                    buddy: false,
                    hero_dbf_id: None,
                    normal_dbf_id: None,
                    golden_dbf_id: None,
                    races,
                    mechanics,
                }
            };
        cards.push(mk_card(
            "BG37_321",
            136_106,
            "Cunning Chameleon",
            vec!["BEAST".into()],
            vec![],
        ));
        cards.push(mk_card(
            "BG37_326",
            136_125,
            "Flying Monkey",
            vec!["BEAST".into()],
            vec!["DEATHRATTLE".into()],
        ));
        cards.push(mk_card(
            "BG36_731",
            132_899,
            "Imp-lusionist",
            vec!["DEMON".into()],
            vec!["DEATHRATTLE".into()],
        ));
        cards.push(mk_card(
            "BG25_032",
            97_535,
            "Peggy Sturdybone",
            vec!["PIRATE".into()],
            vec!["TRIGGER_VISUAL".into()],
        ));
        cards.push(mk_card(
            "BGS_071",
            60_261,
            "Deflect-o-Bot",
            vec!["MECHANICAL".into()],
            vec!["DIVINE_SHIELD".into(), "TRIGGER_VISUAL".into()],
        ));
        cards.sort_by(|a, b| a.id.cmp(&b.id));

        let cunning_monkey =
            entity_with_tags(501, "BG37_321e", &[("TAG_SCRIPT_DATA_NUM_2", "136125")]);
        let cunning_imp =
            entity_with_tags(502, "BG37_321e", &[("TAG_SCRIPT_DATA_NUM_2", "132899")]);
        let sentinel_ench = entity_with_tags(
            503,
            "BG35_341e",
            &[
                ("TAG_SCRIPT_DATA_NUM_1", "1"),
                ("TAG_SCRIPT_DATA_NUM_2", "1"),
            ],
        );
        let hummingbird_pe = entity_with_tags(504, "BG26_805pe", &[("TAG_SCRIPT_DATA_NUM_1", "2")]);

        let mut fight = known_demo_fight();
        fight.friendly = vec![
            bg_state_engine::Minion {
                entity_id: 10,
                card_id: Some("BG37_321".into()),
                position: 1,
                attack: Some(6),
                health: Some(6),
                keywords: vec!["DEATHRATTLE".into()],
                golden: Some(false),
                tavern_tier: Some(4),
                enchantments: vec![cunning_monkey.clone(), cunning_imp.clone()],
            },
            bg_state_engine::Minion {
                entity_id: 11,
                card_id: Some("BG25_032".into()),
                position: 2,
                attack: Some(4),
                health: Some(4),
                keywords: vec![],
                golden: Some(false),
                tavern_tier: Some(4),
                enchantments: Vec::new(),
            },
        ];
        fight.opposing = vec![bg_state_engine::Minion {
            entity_id: 20,
            card_id: Some("BGS_071".into()),
            position: 1,
            attack: Some(6),
            health: Some(4),
            keywords: vec!["DIVINE_SHIELD".into(), "AURA".into()],
            golden: Some(false),
            tavern_tier: Some(3),
            enchantments: vec![sentinel_ench.clone()],
        }];
        if let Some(snap) = fight.snapshot.as_mut() {
            let s = Arc::make_mut(snap);
            s.friendly.minions = vec![
                bg_state_engine::EntityState {
                    entity_id: 10,
                    card_id: Some("BG37_321".into()),
                    enchantments: vec![cunning_monkey, cunning_imp],
                    ..Default::default()
                },
                bg_state_engine::EntityState {
                    entity_id: 11,
                    card_id: Some("BG25_032".into()),
                    ..Default::default()
                },
            ];
            s.opposing.minions = vec![bg_state_engine::EntityState {
                entity_id: 20,
                card_id: Some("BGS_071".into()),
                enchantments: vec![sentinel_ench],
                ..Default::default()
            }];
            s.opposing.player = Some(bg_state_engine::EntityState {
                entity_id: 2,
                enchantments: vec![hummingbird_pe],
                ..Default::default()
            });
        }

        let scenario =
            scenario_from_combat(&fight, &cards, StartMode::FirstAttackSnapshot).unwrap();
        assert_eq!(scenario.friendly.minions[0].extra_deathrattles.len(), 2);
        assert_eq!(scenario.opponent.beast_aura, (2, 0));
        assert_eq!(scenario.opponent.minions[0].tavern_spell_aura, (1, 1));

        let est = super::estimate(&fight, &cards, Settings::default()).unwrap();
        assert!(
            est.unsupported_effects.is_empty(),
            "expected zero partials for Cunning/Peggy/HummingBird/EnchantedSentinel, got: {:?}",
            est.unsupported_effects
        );
    }
}

#[test]
fn season_15_leviathan_uses_new_step_without_losing_logged_bonus() {
    use crate::OnSummonEffect::LurkingLeviathan;
    for (id, logged, step) in [("BG35_602", 5, 3), ("BG35_602_G", 10, 6)] {
        let board = [bg_state_engine::Minion {
            entity_id: 1,
            card_id: Some(id.to_owned()),
            position: 1,
            attack: Some(3),
            health: Some(8),
            keywords: vec![],
            golden: Some(id.ends_with("_G")),
            tavern_tier: Some(5),
            enchantments: vec![],
        }];
        let snapshot = [bg_state_engine::EntityState {
            entity_id: 1,
            tags: [("TAG_SCRIPT_DATA_NUM_2".into(), logged.to_string())].into(),
            ..Default::default()
        }];
        let mut units = super::effects::board_minions_with_mode(
            &board,
            &[],
            Default::default(),
            None,
            Some(&snapshot),
            StartMode::FirstAttackSnapshot,
        )
        .unwrap();
        units[0].apply_season_15_card_rules();
        assert_eq!(
            units[0].stats.on_summon,
            Some(LurkingLeviathan {
                bonus: logged,
                step
            })
        );
        let mut manual = crate::Minion {
            on_summon: crate::rules::on_summon(id, None),
            ..Default::default()
        };
        crate::apply_season_15_card_rules(id, &mut manual);
        assert_eq!(
            manual.on_summon,
            Some(LurkingLeviathan {
                bonus: i32::from(step),
                step
            })
        );
    }
}

#[test]
fn season_15_rules_change_printed_values_without_replacing_observed_stats() {
    let mut observed = crate::Minion {
        attack: 42,
        health: 16,
        tier: 5,
        base_attack: Some(7),
        base_health: Some(7),
        reborn_attack: Some(7),
        golden_upgrade: Some(Box::new(crate::Minion {
            attack: 14,
            health: 14,
            tier: 5,
            golden: true,
            base_attack: Some(14),
            base_health: Some(14),
            reborn_attack: Some(14),
            ..Default::default()
        })),
        ..Default::default()
    };
    crate::apply_season_15_card_rules("BGS_018", &mut observed);
    assert_eq!(
        (observed.attack, observed.health, observed.tier),
        (42, 16, 6)
    );
    assert_eq!(
        (
            observed.base_attack,
            observed.base_health,
            observed.reborn_attack
        ),
        (Some(6), Some(6), Some(6))
    );
    let golden = observed.golden_upgrade.unwrap();
    assert_eq!((golden.attack, golden.health, golden.tier), (12, 12, 6));
    assert_eq!(golden.reborn_attack, Some(12));
}

#[test]
fn goldrinn_blessing_aura_and_patch_37_2_diremuck_extract_cleanly() {
    let mut side = bg_state_engine::SideSnapshot::default();
    side.minions.push(bg_state_engine::EntityState {
        entity_id: 100,
        card_id: Some("BG37_330".into()),
        enchantments: vec![bg_state_engine::EntityState {
            entity_id: 101,
            card_id: Some("BG34_Giant_362e2".into()),
            tags: [
                ("TAG_SCRIPT_DATA_NUM_1".into(), "330".into()),
                ("TAG_SCRIPT_DATA_NUM_2".into(), "90".into()),
            ]
            .into(),
            ..Default::default()
        }],
        ..Default::default()
    });
    assert_eq!(super::side_persistent_beast_aura(Some(&side)), (330, 90));
    assert_eq!(super::side_beast_aura_first_attack(Some(&side)), (330, 90));

    // Patch 37.2 Diremuck Forager without BG27_556pe queues diremuck_summons on a full board.
    let mut opp_side = bg_state_engine::SideSnapshot::default();
    for id in 0..7 {
        opp_side.minions.push(bg_state_engine::EntityState {
            entity_id: 200 + id,
            card_id: Some(if id == 5 { "BG27_556" } else { "BG32_330_G" }.into()),
            ..Default::default()
        });
    }
    let mut wb = crate::Warband {
        minions: vec![crate::Minion::default(); 7],
        ..Default::default()
    };
    let mut unsupported = Vec::new();
    super::apply_side_snapshot_common(
        &opp_side,
        None,
        &[],
        bg_state_engine::CombatSide::Opposing,
        bg_state_engine::Fighter::default(),
        &mut wb,
        crate::StartMode::FirstAttackSnapshot,
        &mut unsupported,
    );
    assert_eq!(wb.effects.diremuck_summons, 1);
    assert!(unsupported.is_empty());

    // Generic DEATHRATTLE tag fallback preserves has_any_deathrattle for Macaw/Shackled Shade
    // while keeping unmodeled_effects accurate.
    let unmodeled_dr_board = vec![bg_state_engine::Minion {
        entity_id: 901,
        card_id: Some("UNKNOWN_DR_CARD".into()),
        position: 1,
        attack: Some(4),
        health: Some(4),
        tavern_tier: Some(3),
        keywords: vec!["DEATHRATTLE".into()],
        golden: Some(false),
        enchantments: Vec::new(),
    }];
    let decoded = super::effects::board_minions_with_carrier(
        &unmodeled_dr_board,
        &[],
        bg_state_engine::Fighter::default(),
        None,
        None,
    )
    .unwrap();
    assert_eq!(
        decoded[0]
            .stats
            .deathrattle
            .as_ref()
            .and_then(|d| d.friendly_effect),
        Some(crate::FriendlyDeathrattle::NoOp)
    );
    assert!(
        decoded[0]
            .unmodeled_effects
            .iter()
            .any(|e| e == "Deathrattle")
    );

    // Unholy Ritual enchantment (BG37_900e) decodes as 1x 1/1 Undead Skeleton (Patch 37.2.2).
    let ritual = crate::rules::enchantment_deathrattle("BG37_900e").expect("BG37_900e supported");
    assert_eq!((ritual.count, ritual.attack, ritual.health), (1, 1, 1));
    assert_eq!(ritual.tribes, vec![crate::Tribe::Undead]);
}

#[test]
fn timewarped_sweep_cards_decode_and_clear_partial_warnings() {
    type TimewarpedCase<'a> = (
        &'a str,
        &'a [&'a str],
        &'a [&'a str],
        &'a [(&'a str, &'a str)],
    );
    let cases: &[TimewarpedCase<'_>] = &[
        ("BG34_Giant_590", &["DEATHRATTLE"], &["DEATHRATTLE"], &[]), // Timewarped Festergut
        (
            "BG34_PreMadeChamp_004",
            &["TRIGGER_VISUAL"],
            &[],
            &[
                ("TAG_SCRIPT_DATA_NUM_1", "11"),
                ("TAG_SCRIPT_DATA_NUM_2", "8"),
            ],
        ), // Timewarped Jungle King
        (
            "BG34_Giant_675",
            &["START_OF_COMBAT"],
            &[],
            &[
                ("TAG_SCRIPT_DATA_NUM_1", "18"),
                ("TAG_SCRIPT_DATA_NUM_2", "18"),
            ],
        ), // Timewarped Stone Drake
        ("BG34_Giant_684", &["START_OF_COMBAT"], &[], &[]),          // Timewarped Ultralisk
        ("BG34_Treasure_994", &["START_OF_COMBAT"], &[], &[]),       // Timewarped Cleaver
        ("BG34_Giant_304", &["DEATHRATTLE"], &["DEATHRATTLE"], &[]), // Timewarped Caretaker
        ("BG34_Giant_328", &["DEATHRATTLE"], &["DEATHRATTLE"], &[]), // Timewarped Busker
        ("BG34_Giant_376", &["AURA"], &["AURA"], &[]),               // Timewarped Deios
        ("BG34_Giant_585", &["BACON_RALLY"], &["BACON_RALLY"], &[]), // Timewarped Sea Glass
        (
            "BG34_PreMadeChamp_091",
            &["BACON_RALLY", "DEATHRATTLE"],
            &["BACON_RALLY", "DEATHRATTLE"],
            &[],
        ), // Timewarped Nest Swarmer
        ("BG37_Giant_806", &["BACON_RALLY"], &["BACON_RALLY"], &[]), // Timewarped Contortionist
        ("BG37_Giant_823", &["TRIGGER_VISUAL"], &[], &[]),           // Timewarped Sabercat
        (
            "BG34_Giant_007",
            &["DIVINE_SHIELD", "TRIGGER_VISUAL"],
            &["DIVINE_SHIELD"],
            &[],
        ), // Timewarped Skipper (non-combat)
    ];

    let mut cards: Vec<bg_card_db::Card> = cases
        .iter()
        .enumerate()
        .map(|(idx, &(card_id, mechanics, _, _))| bg_card_db::Card {
            id: card_id.to_owned(),
            dbf_id: 900_000 + idx as u32,
            name: card_id.to_owned(),
            kind: "MINION".into(),
            tier: Some(5),
            attack: Some(10),
            health: Some(10),
            cost: None,
            pool_minion: false,
            pool_spell: false,
            duos_exclusive: false,
            buddy: false,
            hero_dbf_id: None,
            normal_dbf_id: None,
            golden_dbf_id: None,
            races: Vec::new(),
            mechanics: mechanics.iter().map(|s| (*s).to_owned()).collect(),
        })
        .collect();
    cards.sort_by(|a, b| a.id.cmp(&b.id));

    for (idx, &(card_id, _, keywords, tags)) in cases.iter().enumerate() {
        let board = [bg_state_engine::Minion {
            entity_id: (idx + 1) as u32,
            card_id: Some(card_id.to_owned()),
            position: 1,
            attack: Some(10),
            health: Some(10),
            tavern_tier: Some(5),
            keywords: keywords.iter().map(|s| (*s).to_owned()).collect(),
            golden: Some(false),
            enchantments: Vec::new(),
        }];
        let snapshot = [bg_state_engine::EntityState {
            entity_id: (idx + 1) as u32,
            card_id: Some(card_id.to_owned()),
            tags: tags
                .iter()
                .map(|&(k, v)| (k.to_owned(), v.to_owned()))
                .collect(),
            ..Default::default()
        }];
        let decoded = super::effects::board_minions_with_mode(
            &board,
            &cards,
            bg_state_engine::Fighter::default(),
            None,
            Some(&snapshot),
            StartMode::PreCombat,
        )
        .unwrap();
        assert!(
            decoded[0].unmodeled_effects.is_empty(),
            "{card_id} still reported unmodeled effects: {:?}",
            decoded[0].unmodeled_effects
        );
        if card_id == "BG34_PreMadeChamp_004" {
            assert_eq!(
                decoded[0].stats.on_summon,
                Some(crate::OnSummonEffect::BuffSummonedTribe {
                    tribe: crate::Tribe::Beast,
                    attack: 11,
                    health: 8,
                })
            );
        }
        if card_id == "BG34_Giant_675" {
            assert_eq!(
                decoded[0].stats.start_of_combat_rule,
                Some(crate::StartOfCombatRule::BuffSelf {
                    attack: 18,
                    health: 18,
                })
            );
        }
    }
}

#[test]
fn hammer_hero_and_timewarped_phalanx_decode_logged_script_data_scaling() {
    let mk = |id: &str, name: &str, mechs: &[&str]| Card {
        id: id.into(),
        dbf_id: 0,
        name: name.into(),
        kind: "MINION".into(),
        tier: Some(4),
        attack: Some(4),
        health: Some(4),
        cost: None,
        pool_minion: true,
        pool_spell: false,
        duos_exclusive: false,
        buddy: false,
        hero_dbf_id: None,
        normal_dbf_id: None,
        golden_dbf_id: None,
        races: vec!["MECHANICAL".into()],
        mechanics: mechs.iter().map(|s| (*s).into()).collect(),
    };
    let mut cards = vec![
        mk(
            "BG37_019",
            "Hammer Hero",
            &["DIVINE_SHIELD", "TRIGGER_VISUAL"],
        ),
        mk("BG37_Giant_894", "Timewarped Phalanx", &["DEATHRATTLE"]),
        mk("BG37_014", "Land Upheaver", &["DEATHRATTLE"]),
    ];
    cards.sort_by(|a, b| a.id.cmp(&b.id));

    let hammer_board = [bg_state_engine::Minion {
        entity_id: 7311,
        card_id: Some("BG37_019".into()),
        position: 1,
        attack: Some(62),
        health: Some(65),
        tavern_tier: Some(4),
        keywords: vec!["TAUNT".into(), "DIVINE_SHIELD".into(), "REBORN".into()],
        golden: Some(false),
        enchantments: Vec::new(),
    }];
    let hammer_snap = [bg_state_engine::EntityState {
        entity_id: 7311,
        card_id: Some("BG37_019".into()),
        tags: [
            ("TAG_SCRIPT_DATA_NUM_1".into(), "13".into()),
            ("TAG_SCRIPT_DATA_NUM_2".into(), "13".into()),
        ]
        .into(),
        ..Default::default()
    }];
    let mut decoded_hammer = super::effects::board_minions_with_mode(
        &hammer_board,
        &cards,
        bg_state_engine::Fighter::default(),
        None,
        Some(&hammer_snap),
        StartMode::PreCombat,
    )
    .unwrap();
    decoded_hammer[0].apply_season_15_card_rules();
    assert!(
        decoded_hammer[0].unmodeled_effects.is_empty(),
        "Hammer Hero should have no unmodeled effects: {:?}",
        decoded_hammer[0].unmodeled_effects
    );
    assert_eq!(
        decoded_hammer[0].stats.on_lose_shield,
        Some(crate::OnLoseShieldEffect::BuffWarband {
            attack: 13,
            health: 13,
        })
    );

    let upheaver_board = [bg_state_engine::Minion {
        entity_id: 19084,
        card_id: Some("BG37_014".into()),
        position: 1,
        attack: Some(89),
        health: Some(77),
        tavern_tier: Some(6),
        keywords: vec![
            "TAUNT".into(),
            "REBORN".into(),
            "WINDFURY".into(),
            "DEATHRATTLE".into(),
        ],
        golden: Some(false),
        enchantments: Vec::new(),
    }];
    let upheaver_snap = [bg_state_engine::EntityState {
        entity_id: 19084,
        card_id: Some("BG37_014".into()),
        tags: [
            ("TAG_SCRIPT_DATA_NUM_1".into(), "105".into()),
            ("TAG_SCRIPT_DATA_NUM_2".into(), "70".into()),
        ]
        .into(),
        ..Default::default()
    }];
    let mut decoded_upheaver = super::effects::board_minions_with_mode(
        &upheaver_board,
        &cards,
        bg_state_engine::Fighter::default(),
        None,
        Some(&upheaver_snap),
        StartMode::PreCombat,
    )
    .unwrap();
    decoded_upheaver[0].apply_season_15_card_rules();
    assert!(
        decoded_upheaver[0].unmodeled_effects.is_empty(),
        "Land Upheaver should have no unmodeled effects: {:?}",
        decoded_upheaver[0].unmodeled_effects
    );
    assert_eq!(
        decoded_upheaver[0]
            .stats
            .deathrattle
            .as_ref()
            .and_then(|dr| dr.friendly_effect),
        Some(crate::FriendlyDeathrattle::BuffElementalsByPlayed {
            base_attack: 105,
            base_health: 70,
            per_elemental_attack: 0,
            per_elemental_health: 0,
        })
    );

    let phalanx_board = [bg_state_engine::Minion {
        entity_id: 8001,
        card_id: Some("BG37_Giant_894".into()),
        position: 1,
        attack: Some(12),
        health: Some(12),
        tavern_tier: Some(5),
        keywords: vec!["DEATHRATTLE".into()],
        golden: Some(false),
        enchantments: Vec::new(),
    }];
    let phalanx_snap = [bg_state_engine::EntityState {
        entity_id: 8001,
        card_id: Some("BG37_Giant_894".into()),
        tags: [
            ("TAG_SCRIPT_DATA_NUM_1".into(), "10".into()),
            ("TAG_SCRIPT_DATA_NUM_2".into(), "10".into()),
        ]
        .into(),
        ..Default::default()
    }];
    let mut decoded_phalanx = super::effects::board_minions_with_mode(
        &phalanx_board,
        &cards,
        bg_state_engine::Fighter::default(),
        None,
        Some(&phalanx_snap),
        StartMode::PreCombat,
    )
    .unwrap();
    decoded_phalanx[0].apply_season_15_card_rules();
    assert!(
        decoded_phalanx[0].unmodeled_effects.is_empty(),
        "Timewarped Phalanx should have no unmodeled effects: {:?}",
        decoded_phalanx[0].unmodeled_effects
    );
    assert_eq!(
        decoded_phalanx[0]
            .stats
            .deathrattle
            .as_ref()
            .and_then(|dr| dr.friendly_effect),
        Some(crate::FriendlyDeathrattle::BuffEachTribe {
            attack: 10,
            health: 10,
        })
    );
}

#[test]
fn rapid_reanimation_stored_minion_in_other_is_queued_and_not_flagged_as_active_effect() {
    let mut cards = vec![
        Card {
            id: "BG19_010".into(),
            dbf_id: 70790,
            name: "Sewer Rat".into(),
            kind: "MINION".into(),
            tier: Some(2),
            attack: Some(3),
            health: Some(2),
            cost: None,
            pool_minion: true,
            pool_spell: false,
            duos_exclusive: false,
            buddy: false,
            hero_dbf_id: None,
            normal_dbf_id: None,
            golden_dbf_id: None,
            races: vec!["BEAST".into()],
            mechanics: vec!["DEATHRATTLE".into()],
        },
        Card {
            id: "BG19_010t".into(),
            dbf_id: 70791,
            name: "Half-Shell".into(),
            kind: "MINION".into(),
            tier: Some(1),
            attack: Some(2),
            health: Some(3),
            cost: None,
            pool_minion: false,
            pool_spell: false,
            duos_exclusive: false,
            buddy: false,
            hero_dbf_id: None,
            normal_dbf_id: None,
            golden_dbf_id: None,
            races: vec!["BEAST".into()],
            mechanics: vec!["TAUNT".into()],
        },
    ];
    cards.sort_by(|a, b| a.id.cmp(&b.id));

    let turtles: Vec<bg_state_engine::Minion> = (1..=7_u8)
        .map(|pos| bg_state_engine::Minion {
            entity_id: 100 + u32::from(pos),
            card_id: Some("BG19_010t".into()),
            position: pos,
            attack: Some(2),
            health: Some(3),
            tavern_tier: Some(1),
            keywords: vec!["TAUNT".into()],
            golden: Some(false),
            enchantments: Vec::new(),
        })
        .collect();
    let turtle_entities: Vec<bg_state_engine::EntityState> = turtles
        .iter()
        .map(|m| bg_state_engine::EntityState {
            entity_id: m.entity_id,
            card_id: m.card_id.clone(),
            card_type: Some("MINION".into()),
            zone: Some("PLAY".into()),
            tags: [
                ("ATK".into(), "2".into()),
                ("HEALTH".into(), "3".into()),
                ("TECH_LEVEL".into(), "1".into()),
                ("TAUNT".into(), "1".into()),
            ]
            .into(),
            ..Default::default()
        })
        .collect();

    let mut snap = bg_state_engine::CombatSnapshot::default();
    snap.friendly.seat = 1;
    snap.friendly.minions = vec![turtle_entities[0].clone()];
    snap.opposing.seat = 2;
    snap.opposing.minions = turtle_entities;
    snap.opposing.hero_powers = vec![bg_state_engine::EntityState {
        entity_id: 9086,
        card_id: Some("BG25_HERO_103p".into()),
        card_type: Some("HERO_POWER".into()),
        zone: Some("PLAY".into()),
        tags: [("TAG_SCRIPT_DATA_ENT_1".into(), "9824".into())].into(),
        ..Default::default()
    }];
    // Even if a legacy snapshot carries zone="PLAY" on the backfilled script target in `other`,
    // it must be recognized as Rapid Reanimation's stored minion rather than an active effect.
    snap.opposing.other = vec![bg_state_engine::EntityState {
        entity_id: 9824,
        card_id: Some("BG19_010".into()),
        card_type: Some("MINION".into()),
        zone: Some("PLAY".into()),
        tags: [
            ("ATK".into(), "3".into()),
            ("HEALTH".into(), "2".into()),
            ("TECH_LEVEL".into(), "2".into()),
            ("DEATHRATTLE".into(), "1".into()),
            ("CREATOR".into(), "9086".into()),
        ]
        .into(),
        ..Default::default()
    }];

    let combat = bg_state_engine::Combat {
        round: 9,
        clock: String::new(),
        expected_opponent_seat: None,
        observed_opponent_seat: Some(2),
        observed_opponent_hero: None,
        observed_ghost: Some(false),
        friendly: vec![turtles[0].clone()],
        opposing: turtles,
        setup: bg_state_engine::CombatSetup {
            friendly: bg_state_engine::Fighter {
                tavern_tier: Some(3),
                effective_health: Some(20),
                ..Default::default()
            },
            opposing: bg_state_engine::Fighter {
                tavern_tier: Some(3),
                effective_health: Some(20),
                ..Default::default()
            },
            damage_cap: Some(bg_state_engine::DamageCap::Capped(15)),
            ..Default::default()
        },
        observed_damage: None,
        combat_resolved: false,
        lookahead_revision: 0,
        estimated_combat_secs: None,
        snapshot: Some(std::sync::Arc::new(snap)),
        start: None,
    };

    let scenario = scenario_from_combat(&combat, &cards, StartMode::FirstAttackSnapshot).unwrap();
    assert_eq!(scenario.opponent.saved_units.len(), 1);
    assert_eq!(
        scenario.opponent.space_queue,
        vec![crate::SpaceSummon::SavedExactCopy { saved_idx: 0 }]
    );

    let est = super::estimate(
        &combat,
        &cards,
        Settings {
            iterations: 16,
            seed: 7,
            ..Settings::default()
        },
    )
    .unwrap();
    assert!(
        est.unsupported_effects
            .iter()
            .all(|e| e.card_id.as_deref() != Some("BG19_010")),
        "BG19_010 stored by Rapid Reanimation should not be reported as unsupported: {:?}",
        est.unsupported_effects
    );
}

#[test]
fn observed_season_15_partials_all_clear_with_zero_unsupported_effects() {
    let mk_card = |id: &str,
                   dbf_id: u32,
                   name: &str,
                   tier: u8,
                   atk: i32,
                   hp: i32,
                   races: Vec<&str>,
                   mechanics: Vec<&str>| Card {
        id: id.into(),
        dbf_id,
        name: name.into(),
        kind: "MINION".into(),
        tier: Some(tier),
        attack: Some(atk),
        health: Some(hp),
        cost: None,
        pool_minion: false,
        pool_spell: false,
        duos_exclusive: false,
        buddy: false,
        hero_dbf_id: None,
        normal_dbf_id: None,
        golden_dbf_id: None,
        races: races.into_iter().map(str::to_owned).collect(),
        mechanics: mechanics.into_iter().map(str::to_owned).collect(),
    };
    let mut cards = vec![
        mk_card(
            "BG34_Giant_609",
            128001,
            "Timewarped Ghoul-acabra",
            5,
            6,
            14,
            vec!["UNDEAD", "BEAST"],
            vec!["BACON_TIMEWARPED", "TRIGGER_VISUAL"],
        ),
        mk_card(
            "BG37_Giant_820",
            136011,
            "Timewarped Sergeant",
            5,
            8,
            5,
            vec!["UNDEAD"],
            vec!["BACON_TIMEWARPED", "DEATHRATTLE", "TRIGGER_VISUAL"],
        ),
        mk_card(
            "BG34_Giant_041",
            127501,
            "Timewarped Greenskeeper",
            5,
            6,
            6,
            vec![],
            vec!["BACON_RALLY", "BACON_TIMEWARPED"],
        ),
        mk_card(
            "BG33_115",
            122485,
            "Ride-or-Die",
            2,
            2,
            1,
            vec!["UNDEAD"],
            vec!["AURA", "REBORN"],
        ),
        mk_card(
            "BG26_RLK_824",
            99118,
            "Arms Dealer",
            1,
            2,
            2,
            vec!["UNDEAD"],
            vec!["TRIGGER_VISUAL"],
        ),
        mk_card(
            "BG37_Giant_521",
            135921,
            "Timewarped Soldier",
            5,
            5,
            7,
            vec![],
            vec!["BACON_TIMEWARPED", "TRIGGER_VISUAL"],
        ),
        mk_card(
            "BG34_Giant_074t_G",
            128116,
            "Timewarped Nellie's Ship",
            3,
            16,
            8,
            vec!["BEAST"],
            vec!["BACON_TIMEWARPED", "TRIGGER_VISUAL"],
        ),
        mk_card(
            "BG37_321",
            136106,
            "Cunning Chameleon",
            4,
            5,
            3,
            vec!["BEAST"],
            vec![],
        ),
        mk_card(
            "BG34_856",
            126500,
            "Waveling",
            4,
            3,
            1,
            vec!["ELEMENTAL"],
            vec!["DEATHRATTLE"],
        ),
        mk_card(
            "BG35_881",
            130294,
            "Leyline Surfacer",
            4,
            4,
            6,
            vec!["ELEMENTAL"],
            vec!["BATTLECRY", "DEATHRATTLE"],
        ),
        mk_card(
            "BG37_Giant_825",
            136016,
            "Timewarped Graverobber",
            3,
            4,
            6,
            vec![],
            vec!["BACON_TIMEWARPED"],
        ),
        mk_card(
            "BG28_300",
            104551,
            "Harmless Bonehead",
            1,
            1,
            1,
            vec!["UNDEAD"],
            vec!["DEATHRATTLE"],
        ),
    ];
    cards.sort_by(|a, b| a.id.cmp(&b.id));

    let cunning_waveling = bg_state_engine::EntityState {
        entity_id: 901,
        card_id: Some("BG37_321e".into()),
        tags: [("TAG_SCRIPT_DATA_NUM_2".into(), "126500".into())].into(),
        ..Default::default()
    };
    let cunning_leyline = bg_state_engine::EntityState {
        entity_id: 902,
        card_id: Some("BG37_321e".into()),
        tags: [("TAG_SCRIPT_DATA_NUM_2".into(), "130294".into())].into(),
        ..Default::default()
    };
    let fading_reflection = bg_state_engine::EntityState {
        entity_id: 903,
        card_id: Some("BG37_Giant_825e".into()),
        tags: [("TAG_SCRIPT_DATA_NUM_1".into(), "3727".into())].into(),
        ..Default::default()
    };

    let friendly_board = vec![
        bg_state_engine::Minion {
            entity_id: 1,
            card_id: Some("BG34_Giant_609".into()),
            position: 1,
            attack: Some(6),
            health: Some(14),
            keywords: vec![],
            golden: Some(false),
            tavern_tier: Some(5),
            enchantments: vec![],
        },
        bg_state_engine::Minion {
            entity_id: 2,
            card_id: Some("BG37_Giant_820".into()),
            position: 2,
            attack: Some(20),
            health: Some(10),
            keywords: vec!["DEATHRATTLE".into()],
            golden: Some(false),
            tavern_tier: Some(5),
            enchantments: vec![],
        },
        bg_state_engine::Minion {
            entity_id: 3,
            card_id: Some("BG34_Giant_041".into()),
            position: 3,
            attack: Some(6),
            health: Some(6),
            keywords: vec!["BACON_RALLY".into()],
            golden: Some(false),
            tavern_tier: Some(5),
            enchantments: vec![],
        },
        bg_state_engine::Minion {
            entity_id: 4,
            card_id: Some("BG33_115".into()),
            position: 4,
            attack: Some(2),
            health: Some(1),
            keywords: vec!["AURA".into(), "REBORN".into()],
            golden: Some(false),
            tavern_tier: Some(2),
            enchantments: vec![],
        },
        bg_state_engine::Minion {
            entity_id: 5,
            card_id: Some("BG26_RLK_824".into()),
            position: 5,
            attack: Some(2),
            health: Some(2),
            keywords: vec![],
            golden: Some(false),
            tavern_tier: Some(1),
            enchantments: vec![],
        },
        bg_state_engine::Minion {
            entity_id: 6,
            card_id: Some("BG37_Giant_521".into()),
            position: 6,
            attack: Some(5),
            health: Some(7),
            keywords: vec![],
            golden: Some(false),
            tavern_tier: Some(5),
            enchantments: vec![],
        },
        bg_state_engine::Minion {
            entity_id: 7,
            card_id: Some("BG34_Giant_074t_G".into()),
            position: 7,
            attack: Some(16),
            health: Some(8),
            keywords: vec!["DEATHRATTLE".into()],
            golden: Some(true),
            tavern_tier: Some(3),
            enchantments: vec![],
        },
    ];
    let opposing_board = vec![
        bg_state_engine::Minion {
            entity_id: 11,
            card_id: Some("BG37_321".into()),
            position: 1,
            attack: Some(10),
            health: Some(5),
            keywords: vec!["DEATHRATTLE".into()],
            golden: Some(false),
            tavern_tier: Some(4),
            enchantments: vec![cunning_waveling.clone(), cunning_leyline.clone()],
        },
        bg_state_engine::Minion {
            entity_id: 12,
            card_id: Some("BG37_Giant_825".into()),
            position: 2,
            attack: Some(4),
            health: Some(6),
            keywords: vec!["DEATHRATTLE".into()],
            golden: Some(false),
            tavern_tier: Some(3),
            enchantments: vec![fading_reflection.clone()],
        },
    ];
    let snap = bg_state_engine::CombatSnapshot {
        friendly: bg_state_engine::SideSnapshot {
            seat: 1,
            minions: vec![
                bg_state_engine::EntityState {
                    entity_id: 1,
                    card_id: Some("BG34_Giant_609".into()),
                    tags: [
                        ("TAG_SCRIPT_DATA_NUM_1".into(), "4".into()),
                        ("TAG_SCRIPT_DATA_NUM_2".into(), "3".into()),
                    ]
                    .into(),
                    ..Default::default()
                },
                bg_state_engine::EntityState {
                    entity_id: 2,
                    card_id: Some("BG37_Giant_820".into()),
                    tags: [("TAG_SCRIPT_DATA_NUM_1".into(), "51".into())].into(),
                    ..Default::default()
                },
                bg_state_engine::EntityState {
                    entity_id: 3,
                    card_id: Some("BG34_Giant_041".into()),
                    ..Default::default()
                },
                bg_state_engine::EntityState {
                    entity_id: 4,
                    card_id: Some("BG33_115".into()),
                    ..Default::default()
                },
                bg_state_engine::EntityState {
                    entity_id: 5,
                    card_id: Some("BG26_RLK_824".into()),
                    ..Default::default()
                },
                bg_state_engine::EntityState {
                    entity_id: 6,
                    card_id: Some("BG37_Giant_521".into()),
                    ..Default::default()
                },
                bg_state_engine::EntityState {
                    entity_id: 7,
                    card_id: Some("BG34_Giant_074t_G".into()),
                    ..Default::default()
                },
            ],
            ..Default::default()
        },
        opposing: bg_state_engine::SideSnapshot {
            seat: 2,
            minions: vec![
                bg_state_engine::EntityState {
                    entity_id: 11,
                    card_id: Some("BG37_321".into()),
                    enchantments: vec![cunning_waveling, cunning_leyline],
                    ..Default::default()
                },
                bg_state_engine::EntityState {
                    entity_id: 12,
                    card_id: Some("BG37_Giant_825".into()),
                    tags: [("BACON_EVOLUTION_CARD_ID".into(), "104551".into())].into(),
                    enchantments: vec![fading_reflection],
                    ..Default::default()
                },
            ],
            ..Default::default()
        },
        ..Default::default()
    };
    let combat = Combat {
        round: 8,
        clock: String::new(),
        expected_opponent_seat: Some(2),
        observed_opponent_seat: Some(2),
        observed_opponent_hero: None,
        observed_ghost: Some(false),
        friendly: friendly_board,
        opposing: opposing_board,
        setup: bg_state_engine::CombatSetup {
            first_attacker: Some(CombatSide::Friendly),
            friendly: bg_state_engine::Fighter {
                tavern_tier: Some(5),
                effective_health: Some(30),
                ..Default::default()
            },
            opposing: bg_state_engine::Fighter {
                tavern_tier: Some(5),
                effective_health: Some(30),
                ..Default::default()
            },
            damage_cap: Some(bg_state_engine::DamageCap::Capped(15)),
            ..Default::default()
        },
        observed_damage: None,
        combat_resolved: false,
        lookahead_revision: 0,
        estimated_combat_secs: None,
        snapshot: Some(std::sync::Arc::new(snap)),
        start: None,
    };

    let scenario = scenario_from_combat(&combat, &cards, StartMode::FirstAttackSnapshot).unwrap();
    assert_eq!(
        scenario.friendly.minions[0].deathrattle_warband_scaling,
        Some((4, 3))
    );
    assert_eq!(
        scenario.friendly.minions[1]
            .deathrattle
            .as_ref()
            .and_then(|d| d.friendly_effect),
        Some(crate::FriendlyDeathrattle::BuffOtherMinions {
            attack: 0,
            health: 51
        })
    );
    assert_eq!(
        scenario.friendly.minions[3].other_tribe_attack_aura,
        Some((crate::Tribe::Undead, 1))
    );
    assert_eq!(scenario.opponent.minions[0].extra_deathrattles.len(), 2);
    assert_eq!(scenario.opponent.minions[1].extra_deathrattles.len(), 1);
    assert_eq!(scenario.opponent.minions[1].extra_deathrattles[0].count, 1);
    assert!(
        scenario.opponent.minions[1].extra_deathrattles[0]
            .summoned_deathrattle
            .is_some(),
        "Fading Reflection should carry the destroyed minion's Deathrattle (Harmless Bonehead)"
    );

    let est = super::estimate(
        &combat,
        &cards,
        Settings {
            iterations: 32,
            seed: 42,
            ..Settings::default()
        },
    )
    .unwrap();
    assert!(
        est.unsupported_effects.is_empty(),
        "expected zero unsupported effects across all fixed observed partials, got: {:?}",
        est.unsupported_effects
    );
}
