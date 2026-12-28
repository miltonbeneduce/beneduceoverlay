use bg_sim_core::{Scenario, Settings, simulate};
use serde_json::json;

#[test]
fn solo_stalls_are_distinct_from_mutual_elimination() {
    let warband = |attack| {
        json!({
            "tavern_tier": 1, "hero_health": 30,
            "minions": [{"attack": attack, "health": 1, "tier": 1 }]
        })
    };
    let run = |attack| {
        let scenario = serde_json::from_value(json!({
            "friendly": warband(attack), "opponent": warband(attack)
        }))
        .unwrap();
        simulate(
            &scenario,
            Settings {
                iterations: 40,
                ..Settings::default()
            },
        )
        .unwrap()
    };
    let stalled = run(0);
    assert_eq!(
        (stalled.completed, stalled.ties, stalled.indeterminate),
        (0, 0, 40)
    );
    assert!(stalled.damage.distribution.is_empty());

    let tied = run(1);
    assert_eq!((tied.completed, tied.ties, tied.indeterminate), (40, 40, 0));
    assert_eq!(tied.damage.maximum, Some(0));
}

#[test]
fn empty_opponent_is_exact_and_damage_cap_limits_lethal() {
    let scenario = serde_json::from_value(json!({
        "friendly": { "tavern_tier": 6, "hero_health": 30, "minions": [{ "attack": 42, "health": 42, "tier": 6 }] },
        "opponent": { "tavern_tier": 6, "hero_health": 8, "minions": [] },
        "damage_cap": 5
    })).unwrap();
    let result = simulate(&scenario, Settings::default()).unwrap();
    assert!(result.exact);
    assert_eq!(result.completed, 1);
    assert_eq!((result.wins, result.lethal), (1, 0));
    assert_eq!(result.damage.maximum, Some(5));
}

#[test]
fn cleave_bypasses_taunt_for_adjacent_damage() {
    let scenario = serde_json::from_value(json!({
        "friendly": { "tavern_tier": 4, "hero_health": 10, "minions": [
            { "attack": 4, "health": 5, "tier": 4, "keywords": ["cleave"] }
        ]},
        "opponent": { "tavern_tier": 3, "hero_health": 7, "minions": [
            { "attack": 0, "health": 1, "tier": 1 },
            { "attack": 0, "health": 4, "tier": 2, "keywords": ["taunt"] },
            { "attack": 0, "health": 3, "tier": 1 }
        ]}
    }))
    .unwrap();
    let result = simulate(&scenario, Settings::default()).unwrap();
    assert!(result.exact);
    assert_eq!(result.damage.mean, Some(8.0));
    assert_eq!(result.lethal, 1);
}

#[test]
fn reborn_and_summon_keep_the_fight_running_after_death() {
    let scenario = serde_json::from_value(json!({
        "friendly": { "tavern_tier": 4, "hero_health": 10, "minions": [
            { "attack": 4, "health": 1, "tier": 4, "keywords": ["reborn"], "reborn_attack": 1,
              "deathrattle": { "attack": 1, "health": 1, "tier": 1, "count": 1 }}
        ]},
        "opponent": { "tavern_tier": 3, "hero_health": 9, "minions": [
            { "attack": 1, "health": 4, "tier": 2 }
        ]}
    }))
    .unwrap();
    let result = simulate(
        &scenario,
        Settings {
            iterations: 50,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!((result.completed, result.wins, result.lethal), (50, 50, 50));
    assert_eq!(result.damage.mean, Some(9.0));
}

#[test]
fn results_and_histogram_are_reproducible_without_a_time_budget() {
    let scenario: Scenario =
        serde_json::from_str(include_str!("../../examples/coin-flip.json")).unwrap();
    let settings = Settings {
        iterations: 2_000,
        seed: 731,
        ..Default::default()
    };
    let first = simulate(&scenario, settings).unwrap();
    let second = simulate(&scenario, settings).unwrap();
    assert_eq!(first.completed, settings.iterations);
    assert_eq!(first.wins + first.ties + first.losses, first.completed);
    assert_eq!(
        first
            .damage
            .distribution
            .iter()
            .map(|bin| bin.trials)
            .sum::<u32>(),
        first.completed
    );
    assert_eq!((first.wins, first.losses), (second.wins, second.losses));
    assert!(first.wins > 0 && first.losses > 0);
}

fn scout_match() -> Scenario {
    let mut scene: Scenario = serde_json::from_value(json!({
        "friendly": { "tavern_tier": 2, "hero_health": 30, "minions": [],
            "hand": [{"attack": 3, "health": 3, "tier": 1}] },
        "opponent": { "tavern_tier": 2, "hero_health": 30,
            "minions": [{"attack": 2, "health": 2, "tier": 1}] }
    }))
    .unwrap();
    scene.friendly.hand[0].in_hand_soc = Some(bg_sim_core::InHandStartOfCombat::SummonCopy {
        double_stats: false,
    });
    scene
}

#[test]
fn flighty_scout_must_resolve_before_empty_board_outcomes_on_either_side() {
    for season in [false, true] {
        let mut scene = scout_match();
        scene.friendly.effects.season_15 = season;
        scene.opponent.effects.season_15 = season;
        let run = |s: &Scenario| simulate(s, Settings::default()).unwrap().damage.mean;
        assert_eq!(run(&scene), Some(3.0));
        std::mem::swap(&mut scene.friendly, &mut scene.opponent);
        assert_eq!(run(&scene), Some(-3.0));
        scene.friendly.minions.clear();
        assert_eq!(run(&scene), Some(-3.0));
        scene.friendly.hand = scene.opponent.hand.clone();
        assert_eq!(run(&scene), Some(0.0));
        scene.friendly.hand[0].in_hand_soc = None;
        assert_eq!(run(&scene), Some(-3.0));
    }
}

#[test]
fn golden_flighty_scout_doubles_once_and_first_attack_never_replays_hand() {
    use bg_sim_core::{StartMode, simulate_with_mode};
    let mut scene = scout_match();
    let scout = &mut scene.friendly.hand[0];
    scout.attack = 6;
    scout.health = 6;
    scout.in_hand_soc = Some(bg_sim_core::InHandStartOfCombat::SummonCopy { double_stats: true });
    scene.opponent.minions[0].attack = 11;
    scene.opponent.minions[0].health = 12;
    let run = |s: &Scenario, mode| {
        simulate_with_mode(s, Settings::default(), mode)
            .unwrap()
            .damage
            .mean
    };
    assert_eq!(run(&scene, StartMode::PreCombat), Some(3.0));
    assert_eq!(run(&scene, StartMode::FirstAttackSnapshot), Some(-3.0));
    let mut summoned = scene.friendly.hand[0].clone();
    summoned.attack = 12;
    summoned.health = 12;
    scene.friendly.minions.push(summoned);
    assert_eq!(run(&scene, StartMode::FirstAttackSnapshot), Some(3.0));
    scene.opponent.minions.clear();
    assert_eq!(run(&scene, StartMode::PreCombat), Some(4.0));
    scene
        .friendly
        .minions
        .resize(7, scene.friendly.minions[0].clone());
    assert_eq!(run(&scene, StartMode::PreCombat), Some(9.0));
}
