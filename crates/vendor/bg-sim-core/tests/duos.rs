use bg_sim_core::{DuoScenario, DuoTeam, DuoWarband, Minion, Settings, simulate_duos};

fn warband(tavern_tier: u8, attack: i32, health: i32, tier: u8) -> DuoWarband {
    DuoWarband {
        blood_gem: Default::default(),
        undead_attack_bonus: 0,
        tavern_tier,
        minions: vec![Minion {
            attack,
            health,
            tier,
            ..Minion::default()
        }],
    }
}

fn team(health: u16, front: DuoWarband, reserve: DuoWarband) -> DuoTeam {
    DuoTeam {
        effective_health: health,
        warbands: [front, reserve],
    }
}

fn settings() -> Settings {
    Settings {
        iterations: 40,
        ..Settings::default()
    }
}

#[test]
fn survives_first_fight_with_damage_then_hands_off_after_mutual_elimination() {
    let scenario = DuoScenario {
        friendly: team(30, warband(5, 5, 4, 1), warband(2, 3, 10, 3)),
        opponent: team(5, warband(2, 3, 4, 2), warband(3, 1, 5, 3)),
        damage_cap: None,
    };
    let result = simulate_duos(&scenario, settings()).unwrap();
    assert_eq!((result.wins, result.lethal, result.ties), (40, 40, 0));
    assert_eq!(result.damage.minimum, Some(5));
    assert_eq!(result.damage.maximum, Some(5));
}

#[test]
fn winning_front_gets_reserve_minion_damage_and_applies_one_team_cap() {
    let mut scenario = DuoScenario {
        friendly: team(30, warband(6, 10, 30, 5), warband(7, 1, 1, 7)),
        opponent: team(8, warband(4, 3, 2, 2), warband(5, 3, 2, 3)),
        damage_cap: None,
    };
    let result = simulate_duos(&scenario, settings()).unwrap();
    assert_eq!(result.damage.mean, Some(18.0));
    scenario.damage_cap = Some(8);
    std::mem::swap(&mut scenario.friendly, &mut scenario.opponent);
    let result = simulate_duos(&scenario, settings()).unwrap();
    assert_eq!((result.losses, result.death), (40, 40));
    assert_eq!(result.damage.mean, Some(-8.0));
}

#[test]
fn consumed_shield_stays_consumed_against_the_reserve() {
    let mut front = warband(7, 5, 3, 3);
    front.minions[0]
        .keywords
        .push(bg_sim_core::Keyword::DivineShield);
    let scenario = DuoScenario {
        friendly: team(30, front, warband(2, 2, 4, 2)),
        opponent: team(12, warband(3, 2, 4, 3), warband(3, 3, 5, 3)),
        damage_cap: None,
    };
    let result = simulate_duos(&scenario, settings()).unwrap();
    assert_eq!(result.damage.mean, Some(4.0));
}

#[test]
fn deathrattle_summons_carry_over_to_the_next_pairing() {
    let mut front = warband(6, 5, 1, 6);
    front.minions[0].deathrattle = Some(bg_sim_core::Deathrattle {
        summoned_knight: None,
        friendly_effect: None,
        destroy_killer: false,
        tribes: Vec::new(),
        attack: 4,
        health: 3,
        tier: 1,
        count: 2,
        keywords: Vec::new(),
        friendly_attack_buff: 0,
        summoned_deathrattle: None,
        attack_immediately: false,
    });
    let scenario = DuoScenario {
        friendly: team(30, front, warband(7, 5, 5, 2)),
        opponent: team(15, warband(4, 1, 4, 4), warband(4, 3, 4, 4)),
        damage_cap: None,
    };
    let result = simulate_duos(&scenario, settings()).unwrap();
    assert_eq!(result.damage.mean, Some(9.0));
}

#[test]
fn empty_and_stalled_teams_are_distinct() {
    let empty = DuoWarband {
        blood_gem: Default::default(),
        undead_attack_bonus: 0,
        tavern_tier: 1,
        minions: Vec::new(),
    };
    let mut scenario = DuoScenario {
        friendly: team(10, empty.clone(), empty.clone()),
        opponent: team(10, empty.clone(), empty.clone()),
        damage_cap: None,
    };
    let tie = simulate_duos(&scenario, settings()).unwrap();
    assert!(tie.exact);
    assert_eq!(tie.ties, 1);
    scenario.friendly.warbands[0] = warband(1, 0, 1, 1);
    scenario.opponent.warbands[0] = warband(1, 0, 1, 1);
    let stalled = simulate_duos(&scenario, settings()).unwrap();
    assert_eq!(stalled.indeterminate, 40);
    assert_eq!(stalled.completed, 0);
}

#[test]
fn maximum_fourteen_minion_damage_fits_the_histogram() {
    let minion = warband(7, 20, 20, 7).minions.pop().unwrap();
    let full = DuoWarband {
        blood_gem: Default::default(),
        undead_attack_bonus: 0,
        tavern_tier: 7,
        minions: vec![minion; 7],
    };
    let empty = DuoWarband {
        blood_gem: Default::default(),
        undead_attack_bonus: 0,
        tavern_tier: 1,
        minions: Vec::new(),
    };
    let scenario = DuoScenario {
        friendly: team(40, full.clone(), full),
        opponent: team(40, empty.clone(), empty),
        damage_cap: None,
    };
    let result = simulate_duos(&scenario, settings()).unwrap();
    assert!(result.exact);
    assert_eq!(result.damage.maximum, Some(105));
}

#[test]
fn packaged_duos_scenario_has_reproducible_mixed_outcomes() {
    let scenario: DuoScenario =
        serde_json::from_str(include_str!("../../examples/duos-showdown.json")).unwrap();
    let settings = Settings {
        iterations: 1000,
        ..Settings::default()
    };
    let first = simulate_duos(&scenario, settings).unwrap();
    let second = simulate_duos(&scenario, settings).unwrap();
    assert_eq!(first.completed, 1000);
    assert!(first.wins > 0 && first.losses > 0);
    assert_eq!(
        (first.wins, first.ties, first.losses),
        (second.wins, second.ties, second.losses)
    );
    assert_eq!(
        first
            .damage
            .distribution
            .iter()
            .map(|bin| bin.trials)
            .sum::<u32>(),
        first.completed
    );
}
