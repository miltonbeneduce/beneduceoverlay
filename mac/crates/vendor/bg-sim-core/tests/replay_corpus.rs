use bg_sim_core::{Settings, observed::estimate};
use bg_state_engine::{Combat, CombatSide, Tracker};

fn replay_fight(log: &str) -> Combat {
    let mut tracker = Tracker::default();
    for line in log.lines() {
        tracker.ingest(line.as_bytes());
    }
    let mut snapshot = tracker.snapshot().unwrap();
    assert_eq!(snapshot.fights.len(), 1);
    snapshot.fights.remove(0)
}

#[test]
fn flittering_bat_replay_reproduces_the_observed_damage() {
    let fight = replay_fight(include_str!("corpus/flittering-bat.log"));
    assert_eq!(fight.setup.first_attacker, Some(CombatSide::Opposing));
    assert_eq!(fight.opposing.len(), 4);
    let bat = &fight.opposing[0];
    assert_eq!(bat.card_id.as_deref(), Some("BG36_200"));
    assert_eq!((bat.attack, bat.health), (Some(12), Some(17)));
    assert!(bat.keywords.iter().any(|keyword| keyword == "BACON_RALLY"));
    assert_eq!(fight.observed_damage, Some(-9));
    assert_damage_in_trials(&fight);
}

#[test]
fn leeroy_late_board_replay_preserves_the_uncapped_hero_strike() {
    let fight = replay_fight(include_str!("corpus/leeroy-late-board.log"));
    assert_eq!(fight.round, 15);
    assert_eq!(fight.setup.first_attacker, Some(CombatSide::Opposing));
    assert_eq!(fight.setup.friendly.undead_attack_bonus, Some(358));
    assert_eq!(fight.setup.friendly.eternal_knight_deaths, Some(5));
    assert_eq!(
        fight.setup.damage_cap,
        Some(bg_state_engine::DamageCap::Uncapped)
    );
    assert_eq!((fight.friendly.len(), fight.opposing.len()), (7, 7));
    let leeroy = &fight.opposing[4];
    assert_eq!(leeroy.card_id.as_deref(), Some("BG23_318"));
    assert_eq!(leeroy.keywords, ["DEATHRATTLE"]);
    assert_eq!(fight.observed_damage, Some(28));
    assert_damage_in_trials(&fight);
}

fn assert_damage_in_trials(fight: &Combat) {
    let estimate = estimate(fight, &[], Settings::default()).unwrap();
    assert!(
        estimate
            .simulation
            .damage
            .distribution
            .iter()
            .any(|bin| Some(bin.damage) == fight.observed_damage)
    );
}
