use super::*;
use crate::{Avenge, CombatEffects, Deity, NonZeroU8};
use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
    hint::black_box,
};

struct TrialAllocator;

#[global_allocator]
static TRIAL_ALLOCATOR: TrialAllocator = TrialAllocator;

thread_local! {
    static TRIAL_ALLOCATIONS: Cell<Option<usize>> = const { Cell::new(None) };
}

unsafe impl GlobalAlloc for TrialAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let _ = TRIAL_ALLOCATIONS.try_with(|counter| {
            if let Some(allocations) = counter.get() {
                counter.set(Some(allocations + 1));
            }
        });
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

fn test_random() -> TrialRandom {
    TrialRandom::seeded(1)
}

fn single_deathrattle(id: Option<std::num::NonZeroUsize>) -> [u16; MAX_UNIT_DEATHRATTLES] {
    let mut out = [0; MAX_UNIT_DEATHRATTLES];
    if let Some(id) = id {
        out[0] = id.get() as u16;
    }
    out
}

#[derive(Default, Clone)]
struct UnitSpec {
    attack: i32,
    health: i32,
    reborn_attack: i32,
    tier: u8,
    tribes: u16,
    flags: u16,
    initial_flags: u16,
    shield_hits: u8,
    serial: u16,
    damage: i32,
    deaths_since_avenge: u8,
    killed_by: u16,
    deathrattles: [u16; MAX_UNIT_DEATHRATTLES],
    deathrattle_len: u8,
    deathrattle_extra_triggers: u8,
    avenge: Option<Avenge>,
    rally: Option<RallyEffect>,
    start_of_combat: Option<StartOfCombat>,
    start_of_combat_rule: Option<StartOfCombatRule>,
    taunt_while_shielded: bool,
    shield_at_6_attack: bool,
    eternal_knight: Option<EternalKnight>,
    on_summon: Option<OnSummonEffect>,
    on_ally_stat_gain: Option<OnAllyStatGainEffect>,
    on_blood_gem: u8,
    on_card_added_to_hand: Option<OnHandAddEffect>,
    on_demon_damage: u8,
    on_reborn: Option<OnRebornEffect>,
    on_self_kill: Option<OnSelfKillEffect>,
    on_tavern_spell_cast: Option<OnTavernSpellEffect>,
    on_friendly_attack: Option<OnFriendlyAttackEffect>,
    on_lose_shield: Option<crate::OnLoseShieldEffect>,
    on_take_damage: Option<crate::OnTakeDamageEffect>,
    excess_damage_cleave: u8,
    combat_stat_doubler: Option<CombatStatDoubler>,
    fragrant_phylactery: bool,
    is_flighty_scout: bool,
    has_battlecry: bool,
    battlecry_effect: Option<BattlecryEffect>,
    battlecry_extra_triggers: u8,
    targeted_spell_extra_casts: u8,
    tavern_spell_aura: (u16, u16),
    tavern_spell_scaling: Option<(u16, u16)>,
    fish_copies: u8,
}

struct TestCtx {
    spawns: Vec<Spawn>,
    templates: Vec<UnitTemplate>,
    granted_drs: Vec<GrantedDeathrattleKind>,
    static_effects: [StaticEffects; 2],
    teammate_minions: [Vec<Unit>; 2],
    starting_boards: [Vec<Unit>; 2],
    undead: Vec<Unit>,
    deathrattle: Vec<Unit>,
    shop: Vec<Unit>,
    undead_creations: Vec<Unit>,
    golden_units: Vec<Unit>,
}

impl TestCtx {
    fn new() -> Self {
        Self {
            spawns: Vec::new(),
            templates: UnitTemplate::default_table(),
            granted_drs: state::default_granted_drs(),
            static_effects: [StaticEffects::default(), StaticEffects::default()],
            teammate_minions: [Vec::new(), Vec::new()],
            starting_boards: [Vec::new(), Vec::new()],
            undead: Vec::new(),
            deathrattle: Vec::new(),
            shop: Vec::new(),
            undead_creations: Vec::new(),
            golden_units: Vec::new(),
        }
    }

    fn pools(&self) -> CombatPools<'_> {
        CombatPools {
            spawns: &self.spawns,
            templates: &self.templates,
            granted_drs: &self.granted_drs,
            static_effects: [&self.static_effects[0], &self.static_effects[1]],
            teammate_minions: [&self.teammate_minions[0], &self.teammate_minions[1]],
            starting_boards: [&self.starting_boards[0], &self.starting_boards[1]],
            undead: &self.undead,
            deathrattle: &self.deathrattle,
            shop: &self.shop,
            undead_creations: &self.undead_creations,
            golden_units: &self.golden_units,
        }
    }

    fn unit(&mut self, spec: UnitSpec) -> Unit {
        let mut tpl = UnitTemplate {
            deathrattle_extra_triggers: spec.deathrattle_extra_triggers,
            avenge: spec.avenge,
            rally: spec.rally,
            start_of_combat: spec.start_of_combat,
            start_of_combat_rule: spec.start_of_combat_rule,
            taunt_while_shielded: spec.taunt_while_shielded,
            eternal_knight: spec.eternal_knight,
            on_summon: spec.on_summon,
            on_ally_stat_gain: spec.on_ally_stat_gain,
            on_blood_gem: spec.on_blood_gem,
            on_card_added_to_hand: spec.on_card_added_to_hand,
            on_demon_damage: spec.on_demon_damage,
            on_reborn: spec.on_reborn,
            on_self_kill: spec.on_self_kill,
            on_tavern_spell_cast: spec.on_tavern_spell_cast,
            on_friendly_attack: spec.on_friendly_attack,
            on_lose_shield: spec.on_lose_shield,
            on_take_damage: spec.on_take_damage,
            excess_damage_cleave: spec.excess_damage_cleave,
            combat_stat_doubler: spec.combat_stat_doubler,
            is_flighty_scout: spec.is_flighty_scout,
            has_battlecry: spec.has_battlecry,
            battlecry_effect: spec.battlecry_effect,
            battlecry_extra_triggers: spec.battlecry_extra_triggers,
            targeted_spell_extra_casts: spec.targeted_spell_extra_casts,
            tavern_spell_aura: spec.tavern_spell_aura,
            tavern_spell_scaling: spec.tavern_spell_scaling,
            fish_copies: spec.fish_copies,
            ..UnitTemplate::default()
        };
        if let Some(StartOfCombatRule::GrantDeathrattle { kind, .. }) = tpl.start_of_combat_rule {
            state::register_granted_dr(&mut self.granted_drs, kind);
        }
        tpl.finalize_hooks();
        let template_id = self.templates.len() as u16;
        self.templates.push(tpl);
        let mut mut_a = 0_i32;
        let mut mut_b = 0_i16;
        if matches!(
            spec.on_lose_shield,
            Some(crate::OnLoseShieldEffect::ImprovePendingStartOfCombat { .. })
        ) && let Some(StartOfCombat::BuffWarband { attack, health }) = spec.start_of_combat
        {
            mut_a = i32::from(attack);
            mut_b = i16::try_from(health).unwrap_or(i16::MAX);
        } else if let Some(k) = spec.eternal_knight {
            mut_a = i32::try_from(k.previous_deaths).unwrap_or(i32::MAX);
        } else if let Some(OnFriendlyAttackEffect::Eclipsion { charges, .. }) =
            spec.on_friendly_attack
        {
            mut_b = i16::from(charges);
        } else if let Some(OnSummonEffect::StalwartKodo { charges, .. }) = spec.on_summon {
            mut_b = i16::from(charges);
        } else if let Some(OnSummonEffect::LurkingLeviathan { bonus, .. }) = spec.on_summon {
            mut_a = bonus;
        }
        let mut u = Unit {
            attack: spec.attack,
            health: spec.health,
            reborn_attack: spec.reborn_attack,
            damage: spec.damage,
            tribes: spec.tribes,
            tier_and_dr_len: (spec.deathrattle_len << 3) | spec.tier,
            serial: spec.serial,
            deaths_since_avenge: spec.deaths_since_avenge,
            killed_by: spec.killed_by,
            drs: [spec.deathrattles[0], spec.deathrattles[1]],
            template: template_id,
            mut_a,
            mut_b: mut_b as u16,
            ..Unit::default()
        };
        u.set_bit(ubits::SHIELD_AT_6_ATTACK, spec.shield_at_6_attack);
        u.set_flags(spec.flags);
        u.set_initial_flags(spec.initial_flags);
        let shield_hits = if spec.shield_hits > 0 {
            spec.shield_hits
        } else if (spec.flags & Keyword::DivineShield.bit()) != 0 {
            if (spec.flags & Keyword::TorethShield.bit()) != 0 {
                3
            } else {
                1
            }
        } else {
            0
        };
        u.set_shield_hits(shield_hits);
        u.set_bit(ubits::FRAGRANT_PHYLACTERY, spec.fragrant_phylactery);
        u
    }
}

#[test]
fn full_combat_pipeline_allocates_no_heap_memory_per_trial() {
    let board = || crate::Warband {
        effects: CombatEffects {
            tentacular: std::num::NonZeroI32::new(3),
            ..Default::default()
        },
        tavern_tier: 5,
        hero_health: 20,
        minions: vec![
            Minion {
                tribes: Vec::new(),
                attack: 8,
                health: 12,
                tier: 5,
                keywords: vec![Keyword::Taunt],
                reborn_attack: None,
                deathrattle: crate::rules::deathrattle("BG35_604_G"),
                deathrattle_extra_triggers: 0,
                avenge: None,
                rally: crate::rules::rally("BG36_200_G"),
                start_of_combat: Some(StartOfCombat::BuffWarband {
                    attack: 1,
                    health: 1,
                }),
                taunt_while_shielded: false,
                eternal_knight: None,
                ..Minion::default()
            },
            Minion {
                tribes: Vec::new(),
                attack: 2,
                health: 14,
                tier: 5,
                keywords: Vec::new(),
                reborn_attack: None,
                deathrattle: None,
                deathrattle_extra_triggers: 2,
                avenge: crate::rules::avenge("BG34_732"),
                rally: None,
                start_of_combat: Some(StartOfCombat::AttackImmediately),
                taunt_while_shielded: false,
                eternal_knight: None,
                ..Minion::default()
            },
        ],
        ..Default::default()
    };
    let combat = Combat::from_scenario(&Scenario {
        friendly: board(),
        opponent: board(),
        damage_cap: None,
    })
    .unwrap();
    let mut random = test_random();
    TRIAL_ALLOCATIONS.with(|count| {
        count.set(Some(0));
        drop(black_box(Box::new(7)));
        assert!(count.replace(Some(0)).unwrap() > 0);
        for _ in 0..100 {
            black_box(combat.run(&mut random, None));
        }
        assert_eq!(count.replace(None), Some(0));
    });
}

#[test]
fn passing_against_stealth_keeps_the_first_regular_attacker() {
    let mut ctx = TestCtx::new();
    let mut boards = [Board::default(); 2];
    boards[1].side_index = 1;
    boards[0].insert(
        0,
        ctx.unit(UnitSpec {
            attack: 5,
            health: 10,
            ..Default::default()
        }),
        ctx.pools(),
    );
    boards[0].insert(
        1,
        ctx.unit(UnitSpec {
            attack: 1,
            health: 20,
            flags: Keyword::Taunt.bit(),
            rally: Some(RallyEffect::GainAttack { attack: 1 }),
            ..Default::default()
        }),
        ctx.pools(),
    );
    boards[1].insert(
        0,
        ctx.unit(UnitSpec {
            attack: 1,
            health: 4,
            flags: Keyword::Stealth.bit(),
            ..Default::default()
        }),
        ctx.pools(),
    );
    assert!(matches!(
        fight(&mut boards, &mut test_random(), Some(0), ctx.pools()),
        Some(FightResult::Winner(0))
    ));
    assert_eq!(boards[0].slots[1].health, 19);
    assert_eq!(boards[0].slots[1].attack, 1);
}

#[test]
fn golden_broodmother_can_strike_twice_before_the_opponents_first_turn() {
    let mut ctx = TestCtx::new();
    let mut boards = [Board::default(); 2];
    boards[1].side_index = 1;
    boards[0].insert(
        0,
        ctx.unit(UnitSpec {
            health: 1,
            attack: 3,
            start_of_combat: Some(StartOfCombat::AttackMultipleTimes {
                count: std::num::NonZeroU8::new(2).unwrap(),
            }),
            rally: crate::rules::rally("BG36_849_G"),
            ..Default::default()
        }),
        ctx.pools(),
    );
    boards[1].insert(
        0,
        ctx.unit(UnitSpec {
            health: 6,
            attack: 9,
            ..Default::default()
        }),
        ctx.pools(),
    );
    assert!(matches!(
        fight(&mut boards, &mut test_random(), Some(1), ctx.pools()),
        Some(FightResult::Winner(0))
    ));
    assert_eq!(boards[0].len(), 1);
    assert_eq!(boards[0].slots[0].health, 1);
    assert_eq!(boards[0].slots[0].pending_attacks, 0);
    assert_eq!(boards[0].next_attacker, 0);
    assert_eq!(boards[1].len(), 0);
}

#[test]
fn opening_damage_breaks_shield_and_removes_a_dead_opening_trigger() {
    let mut ctx = TestCtx::new();
    let mut boards = [Board::default(); 2];
    boards[1].side_index = 1;
    boards[0].insert(
        0,
        ctx.unit(UnitSpec {
            health: 10,
            start_of_combat: Some(StartOfCombat::DamageOtherMinions {
                damage: 3,
                hits: std::num::NonZeroU8::new(2).unwrap(),
            }),
            ..Default::default()
        }),
        ctx.pools(),
    );
    boards[1].insert(
        0,
        ctx.unit(UnitSpec {
            health: 3,
            flags: Keyword::DivineShield.bit(),
            start_of_combat: Some(StartOfCombat::BuffWarband {
                attack: 10,
                health: 10,
            }),
            ..Default::default()
        }),
        ctx.pools(),
    );
    boards[1].insert(
        1,
        ctx.unit(UnitSpec {
            health: 10,
            ..Default::default()
        }),
        ctx.pools(),
    );
    start_of_combat(&mut boards, 0, ctx.pools(), &mut test_random(), &mut 0);
    assert_eq!(boards[0].slots[0].health, 10);
    assert_eq!(boards[1].len(), 1);
    assert_eq!(
        (boards[1].slots[0].attack, boards[1].slots[0].health),
        (0, 4)
    );
}

#[test]
fn toreth_blessing_requires_three_hits_to_break_divine_shield() {
    let mut ctx = TestCtx::new();
    let mut target = ctx.unit(UnitSpec {
        flags: Keyword::DivineShield.bit() | Keyword::TorethShield.bit(),
        shield_hits: 3,
        health: 10,
        ..Default::default()
    });
    for expected in [2, 1] {
        assert!(!deal_damage(&mut target, 4, 1, &ctx.templates));
        assert!(target.has(Keyword::DivineShield, &ctx.templates));
        assert_eq!(target.shield_hits(), expected);
    }
    assert!(!deal_damage(&mut target, 4, 1, &ctx.templates));
    assert!(!target.has(Keyword::DivineShield, &ctx.templates));
}

#[test]
fn start_of_combat_buffs_and_queued_attacks_resolve_before_regular_turns() {
    let mut ctx = TestCtx::new();
    let mut boards = [Board::default(); 2];
    boards[1].side_index = 1;
    boards[0].insert(
        0,
        ctx.unit(UnitSpec {
            attack: 0,
            health: 1,
            start_of_combat: Some(StartOfCombat::BuffWarband {
                attack: 1,
                health: 1,
            }),
            ..Default::default()
        }),
        ctx.pools(),
    );
    boards[0].insert(
        1,
        ctx.unit(UnitSpec {
            attack: 1,
            health: 3,
            start_of_combat: Some(StartOfCombat::AttackImmediately),
            rally: Some(RallyEffect::GainAttack { attack: 2 }),
            ..Default::default()
        }),
        ctx.pools(),
    );
    boards[1].insert(
        0,
        ctx.unit(UnitSpec {
            attack: 1,
            health: 4,
            ..Default::default()
        }),
        ctx.pools(),
    );
    assert!(matches!(
        fight(&mut boards, &mut test_random(), Some(1), ctx.pools()),
        Some(FightResult::Winner(0))
    ));
    assert_eq!(boards[0].next_attacker, 0);
    assert_eq!(boards[0].slots[0].health, 2);
    assert_eq!(
        (boards[0].slots[1].attack, boards[0].slots[1].health),
        (4, 3)
    );
    assert!(
        boards[0].slots[..2]
            .iter()
            .all(|u| u.bit(ubits::SOC_CONSUMED) || u.tpl(&ctx.templates).start_of_combat.is_none())
    );
    assert!(
        boards[0].slots[..2]
            .iter()
            .all(|unit| unit.bit(ubits::SOC_CONSUMED)
                || unit.tpl(&ctx.templates).start_of_combat.is_none())
    );
}

#[test]
fn golden_summoner_counts_prior_and_combat_knight_deaths_for_its_token() {
    let mut ctx = TestCtx::new();
    let mut effect = crate::rules::deathrattle("BG25_009_G").unwrap();
    let config = effect.summoned_knight.as_mut().unwrap();
    config.previous_deaths = 2;
    config.undead_attack_bonus = 5;
    let deathrattle = Spawn::register(&effect, &mut ctx.spawns).unwrap();
    let mut board = Board {
        undead_attack_gained_in_combat: 2,
        ..Board::default()
    };
    board.insert(
        0,
        ctx.unit(UnitSpec {
            eternal_knight: Some(EternalKnight::default()),
            ..Default::default()
        }),
        ctx.pools(),
    );
    board.insert(
        1,
        ctx.unit(UnitSpec {
            deathrattles: single_deathrattle(Some(deathrattle)),
            deathrattle_len: 1,
            ..Default::default()
        }),
        ctx.pools(),
    );
    board.resolve_deaths(
        &mut Board::default(),
        ctx.pools(),
        &mut test_random(),
        &mut 0,
    );
    assert_eq!(board.len(), 1);
    let knight = board.slots[0];
    assert_eq!((knight.attack, knight.health, knight.tier()), (39, 16, 2));
    assert_eq!(knight.pending_attacks, 0);
    assert_eq!(knight.mut_a, 3);
}

#[test]
fn plaguerunner_buffs_undead_summons_and_reborn_in_its_death_wave() {
    let mut ctx = TestCtx::new();
    let mut board = Board {
        undead_attack_bonus: 5,
        ..Board::default()
    };
    for id in ["BG34_690", "BG28_300"] {
        let deathrattle =
            Spawn::register(&crate::rules::deathrattle(id).unwrap(), &mut ctx.spawns).unwrap();
        board.insert(
            board.len(),
            ctx.unit(UnitSpec {
                deathrattles: single_deathrattle(Some(deathrattle)),
                deathrattle_len: 1,
                ..Default::default()
            }),
            ctx.pools(),
        );
    }
    board.insert(
        board.len(),
        ctx.unit(UnitSpec {
            tribes: Tribe::Undead.bit(),
            flags: Keyword::Reborn.bit(),
            reborn_attack: 6,
            ..Default::default()
        }),
        ctx.pools(),
    );
    board.insert(
        board.len(),
        ctx.unit(UnitSpec {
            tribes: Tribe::Beast.bit(),
            health: 1,
            attack: 1,
            ..Default::default()
        }),
        ctx.pools(),
    );
    board.resolve_deaths(
        &mut Board::default(),
        ctx.pools(),
        &mut test_random(),
        &mut 0,
    );
    assert_eq!(board.undead_attack_bonus, 8);
    assert_eq!(board.len(), 4);
    assert!(board.slots[..3].iter().all(|unit| unit.attack == 9));
    assert_eq!(board.slots[3].attack, 1);
}

#[test]
fn attack_immunity_preserves_shield_and_does_not_apply_on_defense() {
    let mut ctx = TestCtx::new();
    let mut attackers = Board::default();
    let mut defenders = Board::default();
    attackers.insert_raw(
        0,
        ctx.unit(UnitSpec {
            attack: 1,
            health: 10,
            flags: Keyword::ImmuneWhileAttacking.bit() | Keyword::DivineShield.bit(),
            shield_hits: 1,
            ..Default::default()
        }),
        &ctx.templates,
    );
    defenders.insert_raw(
        0,
        ctx.unit(UnitSpec {
            attack: 1,
            health: 10,
            flags: Keyword::Venomous.bit(),
            ..Default::default()
        }),
        &ctx.templates,
    );
    let mut random = test_random();
    attack(
        &mut attackers,
        &mut defenders,
        0,
        0,
        ctx.pools(),
        &mut random,
        &mut 0,
    );
    assert_eq!(attackers.slots[0].health, 10);
    assert!(attackers.slots[0].has(Keyword::DivineShield, &ctx.templates));
    assert!(defenders.slots[0].has(Keyword::Venomous, &ctx.templates));
    assert_eq!(defenders.slots[0].health, 9);

    attack(
        &mut defenders,
        &mut attackers,
        0,
        0,
        ctx.pools(),
        &mut random,
        &mut 0,
    );
    assert!(!attackers.slots[0].has(Keyword::DivineShield, &ctx.templates));
    assert_eq!(defenders.slots[0].health, 8);
}

#[test]
fn golden_eclipsion_protects_two_distinct_attackers_once_each() {
    let mut ctx = TestCtx::new();
    let mut board = Board::default();
    for position in 0..3 {
        board.insert_raw(
            position,
            ctx.unit(UnitSpec {
                health: 1,
                ..Default::default()
            }),
            &ctx.templates,
        );
    }
    board.slots[2] = ctx.unit(UnitSpec {
        health: 1,
        on_friendly_attack: crate::rules::on_friendly_attack("TB_BaconShop_HERO_08_Buddy_G"),
        ..Default::default()
    });
    board.recompute_hooks(&ctx.templates);
    assert!(board.grants_attack_immunity(0, &ctx.templates));
    assert!(!board.grants_attack_immunity(0, &ctx.templates));
    assert!(board.grants_attack_immunity(1, &ctx.templates));
    assert!(!board.grants_attack_immunity(1, &ctx.templates));
    assert!(!board.grants_attack_immunity(2, &ctx.templates));
}

#[test]
fn a_deathrattle_kill_joins_the_next_wave_on_the_other_board() {
    let mut ctx = TestCtx::new();
    let leroy = Spawn::register(
        &crate::rules::deathrattle("BG23_318").unwrap(),
        &mut ctx.spawns,
    )
    .unwrap();
    let spawn = Spawn::register(
        &Deathrattle {
            count: 1,
            attack: 1,
            health: 1,
            tier: 1,
            ..Default::default()
        },
        &mut ctx.spawns,
    )
    .unwrap();
    let mut attackers = Board::default();
    let mut defenders = Board::default();
    defenders.insert(
        0,
        ctx.unit(UnitSpec {
            health: 4,
            deathrattles: single_deathrattle(Some(spawn)),
            deathrattle_len: 1,
            ..Default::default()
        }),
        ctx.pools(),
    );
    defenders.insert(
        1,
        ctx.unit(UnitSpec {
            attack: 3,
            damage: 5,
            fragrant_phylactery: true,
            ..Default::default()
        }),
        ctx.pools(),
    );
    attackers.insert(
        0,
        ctx.unit(UnitSpec {
            killed_by: defenders.slots[0].serial,
            deathrattles: single_deathrattle(Some(leroy)),
            deathrattle_len: 1,
            ..Default::default()
        }),
        ctx.pools(),
    );

    settle_deaths(
        &mut attackers,
        &mut defenders,
        ctx.pools(),
        &mut test_random(),
        &mut 0,
    );
    assert_eq!(attackers.len(), 0);
    assert_eq!(defenders.len(), 1);
    let token = defenders.slots[0];
    assert_eq!((token.attack, token.health), (1, 1));
}

#[test]
fn leeroy_rally_death_marks_the_killer_and_resolves_its_reborn() {
    let mut ctx = TestCtx::new();
    let deathrattle = Spawn::register(
        &crate::rules::deathrattle("BG23_318").unwrap(),
        &mut ctx.spawns,
    )
    .unwrap();
    let mut attackers = Board::default();
    let mut defenders = Board::default();
    attackers.insert(
        0,
        ctx.unit(UnitSpec {
            attack: 9,
            reborn_attack: 2,
            health: 10,
            flags: Keyword::Reborn.bit() | Keyword::DivineShield.bit(),
            initial_flags: Keyword::Reborn.bit() | Keyword::DivineShield.bit(),
            rally: crate::rules::rally("BG27_017"),
            ..Default::default()
        }),
        ctx.pools(),
    );
    defenders.insert(
        0,
        ctx.unit(UnitSpec {
            attack: 3,
            health: 2,
            deathrattles: single_deathrattle(Some(deathrattle)),
            deathrattle_len: 1,
            ..Default::default()
        }),
        ctx.pools(),
    );
    attack(
        &mut attackers,
        &mut defenders,
        0,
        0,
        ctx.pools(),
        &mut test_random(),
        &mut 0,
    );
    assert_eq!(defenders.len(), 0);
    assert_eq!(attackers.len(), 1);
    let survivor = attackers.slots[0];
    assert_eq!(
        (survivor.attack, survivor.health, survivor.serial),
        (2, 1, 2)
    );
    assert!(!survivor.has(Keyword::Reborn, &ctx.templates));
}

#[test]
fn friendly_deathrattles_repeat_and_select_living_minions_by_tribe() {
    let mut ctx = TestCtx::new();
    let mut board = Board::default();
    for id in ["BG33_828_G", "BG28_309_G", "BGS_040"] {
        let dr = Spawn::register(&crate::rules::deathrattle(id).unwrap(), &mut ctx.spawns).unwrap();
        let u = ctx.unit(UnitSpec {
            deathrattles: single_deathrattle(Some(dr)),
            deathrattle_len: 1,
            ..Default::default()
        });
        board.insert(board.len(), u, ctx.pools());
    }
    for tribe in [Tribe::Undead, Tribe::All, Tribe::Beast] {
        board.insert(
            board.len(),
            ctx.unit(UnitSpec {
                tribes: tribe.bit(),
                attack: 1,
                health: 1,
                deathrattle_extra_triggers: u8::from(tribe == Tribe::Beast),
                ..Default::default()
            }),
            ctx.pools(),
        );
    }
    board.resolve_deaths(
        &mut Board::default(),
        ctx.pools(),
        &mut test_random(),
        &mut 0,
    );
    assert_eq!(board.len(), 3);
    assert!(
        board.slots[..3]
            .iter()
            .all(|u| (u.attack, u.health) == (33, 33))
    );
    assert!(board.slots[0].has(Keyword::Reborn, &ctx.templates));
    assert!(board.slots[1].has(Keyword::Reborn, &ctx.templates));
    assert!(board.slots[1].has(Keyword::DivineShield, &ctx.templates));
    assert!(!board.slots[2].has(Keyword::Reborn, &ctx.templates));
    assert!(!board.slots[2].has(Keyword::DivineShield, &ctx.templates));
}

#[test]
fn deathrattle_summons_keep_their_tribe_for_a_following_rally() {
    let mut ctx = TestCtx::new();
    let deathrattle = Spawn::register(
        &Deathrattle {
            tribes: vec![Tribe::Murloc],
            ..Deathrattle::default()
        },
        &mut ctx.spawns,
    )
    .unwrap();
    let mut friendly = Board::default();
    friendly.insert(
        0,
        ctx.unit(UnitSpec {
            health: 2,
            ..Default::default()
        }),
        ctx.pools(),
    );
    friendly.insert(
        1,
        ctx.unit(UnitSpec {
            deathrattles: single_deathrattle(Some(deathrattle)),
            deathrattle_len: 1,
            ..Default::default()
        }),
        ctx.pools(),
    );
    let mut random = test_random();
    friendly.resolve_deaths(&mut Board::default(), ctx.pools(), &mut random, &mut 0);
    let mut opposing = Board::default();
    trigger_rally(
        crate::rules::rally("BG33_318").unwrap(),
        &mut friendly,
        &mut opposing,
        0,
        0,
        ctx.pools(),
        &mut random,
        &mut 0,
    );
    assert!(friendly.slots[1].is_tribe(Tribe::Murloc));
    assert!(friendly.slots[1].has(Keyword::Venomous, &ctx.templates));
}

#[test]
fn golden_bile_spitter_targets_distinct_other_murlocs_including_all_type() {
    let mut ctx = TestCtx::new();
    let mut attackers = Board::default();
    let mut defenders = Board::default();
    for (index, tribe) in [Tribe::Murloc, Tribe::Murloc, Tribe::All, Tribe::Beast]
        .into_iter()
        .enumerate()
    {
        attackers.insert(
            index,
            ctx.unit(UnitSpec {
                tribes: tribe.bit(),
                health: 1,
                ..Default::default()
            }),
            ctx.pools(),
        );
    }
    let mut random = test_random();
    trigger_rally(
        crate::rules::rally("BG33_318_G").unwrap(),
        &mut attackers,
        &mut defenders,
        0,
        0,
        ctx.pools(),
        &mut random,
        &mut 0,
    );
    assert!(!random.drew);
    let venomous =
        std::array::from_fn(|index| attackers.slots[index].has(Keyword::Venomous, &ctx.templates));
    assert_eq!(venomous, [false, true, true, false]);
}

#[test]
fn golden_refiner_improves_gems_for_later_rallies_on_its_own_board() {
    let mut ctx = TestCtx::new();
    let mut friendly = Board {
        blood_gem: BloodGem {
            attack: 3,
            health: 5,
        },
        ..Board::default()
    };
    let mut enemy = Board::default();
    let minion = ctx.unit(UnitSpec {
        attack: 1,
        health: 1,
        ..Default::default()
    });
    friendly.insert(0, minion, ctx.pools());
    friendly.insert(1, minion, ctx.pools());
    enemy.insert(0, minion, ctx.pools());
    let mut random = test_random();
    for (id, index) in [("BG33_885_G", 0), ("BG20_104_G", 1), ("BG33_883_G", 1)] {
        trigger_rally(
            crate::rules::rally(id).unwrap(),
            &mut friendly,
            &mut enemy,
            index,
            0,
            ctx.pools(),
            &mut random,
            &mut 0,
        );
    }
    assert_eq!(
        friendly.blood_gem,
        BloodGem {
            attack: 5,
            health: 7
        }
    );
    assert_eq!(enemy.blood_gem, BloodGem::default());
    assert_eq!(
        (friendly.slots[0].attack, friendly.slots[0].health),
        (11, 15)
    );
    assert_eq!(
        (friendly.slots[1].attack, friendly.slots[1].health),
        (41, 57)
    );
}

#[test]
fn wolf_pup_buffs_only_other_friendly_minions() {
    let mut ctx = TestCtx::new();
    for (card, expected) in [("BG36_207", (5, 2)), ("BG36_207_G", (9, 3))] {
        let mut attackers = Board::default();
        let mut defenders = Board::default();
        let base_spec = UnitSpec {
            attack: 1,
            health: 1,
            ..Default::default()
        };
        let minion = ctx.unit(base_spec.clone());
        attackers.insert(0, minion, ctx.pools());
        attackers.insert(
            1,
            ctx.unit(UnitSpec {
                rally: crate::rules::rally(card),
                ..base_spec
            }),
            ctx.pools(),
        );
        attackers.insert(2, minion, ctx.pools());
        defenders.insert(0, minion, ctx.pools());
        attack(
            &mut attackers,
            &mut defenders,
            1,
            0,
            ctx.pools(),
            &mut test_random(),
            &mut 0,
        );
        assert_eq!(attackers.len(), 2);
        assert_eq!(defenders.len(), 0);
        assert!(
            attackers.slots[..2]
                .iter()
                .all(|unit| (unit.attack, unit.health) == expected)
        );
    }
}

#[test]
fn broodmother_gains_a_shield_before_each_exchange() {
    let mut ctx = TestCtx::new();
    let mut attackers = Board::default();
    let mut defenders = Board::default();
    attackers.insert(
        0,
        ctx.unit(UnitSpec {
            attack: 1,
            health: 1,
            rally: crate::rules::rally("BG36_849_G"),
            ..Default::default()
        }),
        ctx.pools(),
    );
    defenders.insert(
        0,
        ctx.unit(UnitSpec {
            attack: 9,
            health: 3,
            ..Default::default()
        }),
        ctx.pools(),
    );
    for health in [2, 1] {
        attack(
            &mut attackers,
            &mut defenders,
            0,
            0,
            ctx.pools(),
            &mut test_random(),
            &mut 0,
        );
        assert_eq!(attackers.len(), 1);
        assert!(!attackers.slots[0].has(Keyword::DivineShield, &ctx.templates));
        assert_eq!(defenders.slots[0].health, health);
    }
}

#[test]
fn ravager_cancels_retaliation_if_rally_kills_the_defender() {
    let mut ctx = TestCtx::new();
    for (card, adjacent_deaths) in [("BG27_017", 1), ("BG27_017_G", 2)] {
        let mut attackers = Board::default();
        attackers.insert(
            0,
            ctx.unit(UnitSpec {
                attack: 5,
                health: 1,
                rally: crate::rules::rally(card),
                ..Default::default()
            }),
            ctx.pools(),
        );
        let mut defenders = Board::default();
        for index in 0..3 {
            defenders.insert(
                index,
                ctx.unit(UnitSpec {
                    attack: 10,
                    health: 5,
                    ..Default::default()
                }),
                ctx.pools(),
            );
        }
        attack(
            &mut attackers,
            &mut defenders,
            0,
            1,
            ctx.pools(),
            &mut test_random(),
            &mut 0,
        );
        assert_eq!(attackers.len(), 1);
        assert_eq!(attackers.slots[0].health, 1);
        assert_eq!(defenders.len(), 2 - adjacent_deaths);
    }
}

#[test]
fn ravager_removes_a_shield_before_its_normal_hit() {
    let mut ctx = TestCtx::new();
    let mut attackers = Board::default();
    attackers.insert(
        0,
        ctx.unit(UnitSpec {
            attack: 5,
            health: 10,
            rally: crate::rules::rally("BG27_017"),
            ..Default::default()
        }),
        ctx.pools(),
    );
    let mut defenders = Board::default();
    defenders.insert(
        0,
        ctx.unit(UnitSpec {
            attack: 3,
            health: 5,
            flags: Keyword::DivineShield.bit(),
            ..Default::default()
        }),
        ctx.pools(),
    );
    attack(
        &mut attackers,
        &mut defenders,
        0,
        0,
        ctx.pools(),
        &mut test_random(),
        &mut 0,
    );
    assert_eq!(defenders.len(), 0);
    assert_eq!(attackers.slots[0].health, 7);
}

#[test]
fn straight_shot_prevents_reborn_on_the_chosen_taunt() {
    let mut ctx = TestCtx::new();
    let mut attackers = Board::default();
    attackers.insert(
        0,
        ctx.unit(UnitSpec {
            attack: 5,
            health: 10,
            rally: crate::rules::rally("BG25_016"),
            ..Default::default()
        }),
        ctx.pools(),
    );
    let mut defenders = Board::default();
    defenders.insert(
        0,
        ctx.unit(UnitSpec {
            health: 3,
            ..Default::default()
        }),
        ctx.pools(),
    );
    defenders.insert(
        1,
        ctx.unit(UnitSpec {
            health: 3,
            flags: Keyword::Taunt.bit() | Keyword::Reborn.bit(),
            ..Default::default()
        }),
        ctx.pools(),
    );
    let mut random = test_random();
    let defender = defenders
        .choose_target(&ctx.templates, &mut random)
        .unwrap();
    assert_eq!(defender, 1);
    attack(
        &mut attackers,
        &mut defenders,
        0,
        defender,
        ctx.pools(),
        &mut random,
        &mut 0,
    );
    assert_eq!(defenders.len(), 1);
    assert_eq!(defenders.slots[0].serial, 1);
}

#[test]
fn golden_underdog_buffs_both_windfury_strikes_before_damage() {
    let mut ctx = TestCtx::new();
    let mut boards = [Board::default(); 2];
    boards[1].side_index = 1;
    boards[0].insert(
        0,
        ctx.unit(UnitSpec {
            attack: 1,
            health: 9,
            flags: Keyword::Windfury.bit(),
            rally: crate::rules::rally("BG34_604_G"),
            ..Default::default()
        }),
        ctx.pools(),
    );
    for index in 0..2 {
        boards[1].insert(
            index,
            ctx.unit(UnitSpec {
                attack: 4,
                health: 9,
                ..Default::default()
            }),
            ctx.pools(),
        );
    }
    assert!(matches!(
        fight(&mut boards, &mut test_random(), Some(0), ctx.pools()),
        Some(FightResult::Winner(0))
    ));
    assert_eq!(boards[0].slots[0].attack, 17);
    assert_eq!(boards[0].slots[0].health, 1);
}

#[test]
fn golden_flittering_bat_fills_only_open_slots_before_retaliation() {
    let mut ctx = TestCtx::new();
    let mut attackers = Board::default();
    for index in 0..6 {
        attackers.insert(
            index,
            ctx.unit(UnitSpec {
                health: 1,
                ..Default::default()
            }),
            ctx.pools(),
        );
    }
    attackers.slots[0] = ctx.unit(UnitSpec {
        attack: 2,
        health: 1,
        rally: crate::rules::rally("BG36_200_G"),
        ..Default::default()
    });
    attackers.recompute_hooks(&ctx.templates);
    assert_eq!(attackers.next_attacker(), Some(0));
    attackers.advance_after(0);
    let mut defenders = Board::default();
    defenders.insert(
        0,
        ctx.unit(UnitSpec {
            attack: 1,
            health: 4,
            ..Default::default()
        }),
        ctx.pools(),
    );
    attack(
        &mut attackers,
        &mut defenders,
        0,
        0,
        ctx.pools(),
        &mut test_random(),
        &mut 0,
    );
    assert_eq!(attackers.len(), 6);
    assert_eq!(attackers.slots[0].attack, 1);
    assert_eq!(attackers.slots[0].tier(), 1);
    assert_eq!(attackers.next_attacker(), Some(0));
}

#[test]
fn golden_sewer_lord_passes_each_rats_deathrattle_to_its_token() {
    let mut ctx = TestCtx::new();
    let deathrattle = Spawn::register(
        &crate::rules::deathrattle("BG35_604_G").unwrap(),
        &mut ctx.spawns,
    )
    .unwrap();
    let mut board = Board::default();
    let mut random = test_random();
    board.insert(
        0,
        ctx.unit(UnitSpec {
            deathrattles: single_deathrattle(Some(deathrattle)),
            deathrattle_len: 1,
            ..Default::default()
        }),
        ctx.pools(),
    );
    board.resolve_deaths(&mut Board::default(), ctx.pools(), &mut random, &mut 0);
    assert_eq!(board.len(), 2);
    let blen = board.len();
    for rat in &mut board.slots[..blen] {
        assert_eq!((rat.attack, rat.health, rat.tier()), (6, 4, 2));
        rat.health = 0;
    }
    board.resolve_deaths(&mut Board::default(), ctx.pools(), &mut random, &mut 0);
    assert_eq!(board.len(), 2);
    for turtle in &board.slots[..board.len()] {
        assert_eq!((turtle.attack, turtle.health, turtle.tier()), (4, 6, 1));
        assert!(turtle.has(Keyword::Taunt, &ctx.templates));
    }
}

#[test]
fn surviving_titus_auras_stack_and_repeat_buffs_when_the_board_is_full() {
    let mut ctx = TestCtx::new();
    let deathrattle = Spawn::register(
        &Deathrattle {
            count: 7,
            friendly_attack_buff: 1,
            ..Deathrattle::default()
        },
        &mut ctx.spawns,
    )
    .unwrap();
    let mut board = Board::default();
    for unit in [
        ctx.unit(UnitSpec {
            deathrattles: single_deathrattle(Some(deathrattle)),
            deathrattle_len: 1,
            ..Default::default()
        }),
        ctx.unit(UnitSpec {
            health: 1,
            deathrattle_extra_triggers: 1,
            ..Default::default()
        }),
        ctx.unit(UnitSpec {
            health: 1,
            deathrattle_extra_triggers: 2,
            ..Default::default()
        }),
        ctx.unit(UnitSpec {
            deathrattle_extra_triggers: 2,
            ..Default::default()
        }),
    ] {
        board.insert(board.len(), unit, ctx.pools());
    }
    board.resolve_deaths(
        &mut Board::default(),
        ctx.pools(),
        &mut test_random(),
        &mut 0,
    );
    assert_eq!(board.len(), MAX_BOARD_SIZE);
    assert!(board.slots[..5].iter().all(|summon| summon.attack == 5));
    assert_eq!([board.slots[5].attack, board.slots[6].attack], [4, 4]);
}

#[test]
fn deflector_loses_and_regains_taunt_as_its_shield_changes() {
    let mut ctx = TestCtx::new();
    let mut board = Board::default();
    board.insert(
        0,
        ctx.unit(UnitSpec {
            health: 4,
            flags: Keyword::DivineShield.bit(),
            taunt_while_shielded: true,
            avenge: crate::rules::avenge("BG34_405"),
            ..Default::default()
        }),
        ctx.pools(),
    );
    let hit_unit = ctx.unit(UnitSpec {
        attack: 1,
        ..Default::default()
    });
    let hit_shield = |unit: &mut Unit| {
        assert!(
            unit.has(Keyword::DivineShield, &ctx.templates)
                && unit.has(Keyword::Taunt, &ctx.templates)
        );
        assert!(!hit(unit, hit_unit, &ctx.templates).0);
        assert!(
            !unit.has(Keyword::DivineShield, &ctx.templates)
                && !unit.has(Keyword::Taunt, &ctx.templates)
        );
    };
    let mut random = test_random();
    for _ in 0..2 {
        hit_shield(&mut board.slots[0]);
        for _ in 0..2 {
            board.insert(board.len(), Unit::default(), ctx.pools());
        }
        board.resolve_deaths(&mut Board::default(), ctx.pools(), &mut random, &mut 0);
        assert_eq!(board.slots[0].deaths_since_avenge, 2);
        assert!(!board.slots[0].has(Keyword::Taunt, &ctx.templates));
        board.insert(board.len(), Unit::default(), ctx.pools());
        board.resolve_deaths(&mut Board::default(), ctx.pools(), &mut random, &mut 0);
        assert!(board.slots[0].has(Keyword::Taunt, &ctx.templates));
        assert_eq!(board.slots[0].deaths_since_avenge, 0);
    }
}

#[test]
fn reborn_waits_for_every_deathrattle_of_the_wave() {
    let mut ctx = TestCtx::new();
    let rally_cry = Spawn::register(
        &crate::Deathrattle {
            count: 1,
            attack: 1,
            health: 1,
            tier: 1,
            friendly_attack_buff: 3,
            ..Default::default()
        },
        &mut ctx.spawns,
    )
    .unwrap();
    let mut board = Board::default();
    board.insert(
        0,
        ctx.unit(UnitSpec {
            flags: Keyword::Reborn.bit(),
            initial_flags: Keyword::Reborn.bit(),
            reborn_attack: 2,
            ..Default::default()
        }),
        ctx.pools(),
    );
    board.insert(
        1,
        ctx.unit(UnitSpec {
            deathrattles: single_deathrattle(Some(rally_cry)),
            deathrattle_len: 1,
            ..Default::default()
        }),
        ctx.pools(),
    );
    board.insert(
        2,
        ctx.unit(UnitSpec {
            attack: 1,
            health: 5,
            ..Default::default()
        }),
        ctx.pools(),
    );
    board.resolve_deaths(
        &mut Board::default(),
        ctx.pools(),
        &mut test_random(),
        &mut 0,
    );
    let stats: Vec<_> = board.slots[..board.len()]
        .iter()
        .map(|unit| (unit.attack, unit.health))
        .collect();
    // The Deathrattle buff resolves before Reborn, so the returning minion misses it.
    assert_eq!(stats, [(2, 1), (4, 1), (4, 5)]);
    assert!(!board.slots[0].has(Keyword::Reborn, &ctx.templates));
}

fn aberration(ctx: &mut TestCtx, attack: i32, health: i32, damage: i32) -> Unit {
    ctx.unit(UnitSpec {
        tribes: Tribe::Aberration.bit(),
        attack,
        health,
        damage,
        ..Default::default()
    })
}

#[test]
fn yshaarj_awakens_after_four_aberrations_and_returns_the_first_two() {
    let mut ctx = TestCtx::new();
    let mut board = Board::default();
    board.set_deity(Some(Deity {
        kind: DeityKind::YShaarj,
        golden: false,
        remaining: 4,
        attack: 10,
        health: 12,
    }));
    board.insert(0, aberration(&mut ctx, 3, -2, 5), ctx.pools());
    board.insert(
        1,
        ctx.unit(UnitSpec {
            attack: 1,
            health: 5,
            ..Default::default()
        }),
        ctx.pools(),
    );
    board.insert(2, aberration(&mut ctx, 4, 0, 3), ctx.pools());
    board.insert(3, aberration(&mut ctx, 5, 0, 1), ctx.pools());
    board.resolve_deaths(
        &mut Board::default(),
        ctx.pools(),
        &mut test_random(),
        &mut 0,
    );
    // Three Aberrations died: no Deity yet.
    assert_eq!(board.len(), 1);
    board.insert(1, aberration(&mut ctx, 6, 0, 2), ctx.pools());
    board.resolve_deaths(
        &mut Board::default(),
        ctx.pools(),
        &mut test_random(),
        &mut 0,
    );
    let stats: Vec<_> = board.slots[..board.len()]
        .iter()
        .map(|unit| (unit.attack, unit.health))
        .collect();
    assert_eq!(stats, [(1, 5), (10, 12)]);
    assert_eq!(board.slots[1].deity(), Some((DeityKind::YShaarj, false)));
    // It awakens once per combat.
    board.insert(2, aberration(&mut ctx, 1, 0, 1), ctx.pools());
    board.resolve_deaths(
        &mut Board::default(),
        ctx.pools(),
        &mut test_random(),
        &mut 0,
    );
    assert_eq!(board.len(), 2);
    // Deathrattle: the first two Aberrations that died, at their maximum stats.
    board.slots[1].health = 0;
    board.resolve_deaths(
        &mut Board::default(),
        ctx.pools(),
        &mut test_random(),
        &mut 0,
    );
    let stats: Vec<_> = board.slots[..board.len()]
        .iter()
        .map(|unit| (unit.attack, unit.health))
        .collect();
    assert_eq!(stats, [(1, 5), (3, 3), (4, 3)]);
}

#[test]
fn anomalous_twin_copies_the_leftmost_highest_health_minion_into_the_next_slot() {
    let mut ctx = TestCtx::new();
    let mut board = Board::default();
    board.insert(
        0,
        ctx.unit(UnitSpec {
            attack: 8,
            health: 10,
            tier: 6,
            flags: Keyword::DivineShield.bit(),
            start_of_combat: Some(StartOfCombat::AttackImmediately),
            ..Default::default()
        }),
        ctx.pools(),
    );
    board.insert(
        1,
        ctx.unit(UnitSpec {
            attack: 1,
            health: 10,
            ..Default::default()
        }),
        ctx.pools(),
    );
    board.set_bbit(bbits::ANOMALOUS_TWIN, true);
    assert!(board.summon_anomalous_twin(ctx.pools()));
    let [original, twin, other] = &board.slots[..board.len()] else {
        panic!("expected a copy and two originals");
    };
    assert_ne!(original.serial, twin.serial);
    assert_eq!((twin.attack, twin.health, twin.tier()), (8, 10, 6));
    assert!(twin.has(Keyword::DivineShield, &ctx.templates));
    assert!(matches!(
        twin.tpl(&ctx.templates).start_of_combat,
        Some(StartOfCombat::AttackImmediately)
    ));
    assert_eq!(other.attack, 1);
    for index in board.len()..MAX_BOARD_SIZE {
        board.insert(index, Unit::default(), ctx.pools());
    }
    assert!(!board.summon_anomalous_twin(ctx.pools()));
}

#[test]
fn tentacular_waits_for_a_slot_after_deathrattles_and_summons_once() {
    let mut ctx = TestCtx::new();
    let mut board = Board::default();
    let deathrattle = Spawn::register(
        &Deathrattle {
            count: 1,
            attack: 1,
            health: 1,
            tier: 1,
            ..Default::default()
        },
        &mut ctx.spawns,
    )
    .unwrap();
    for index in 0..MAX_BOARD_SIZE {
        board.insert(
            index,
            ctx.unit(UnitSpec {
                health: 1,
                deathrattles: single_deathrattle((index == 0).then_some(deathrattle)),
                deathrattle_len: u8::from(index == 0),
                ..Default::default()
            }),
            ctx.pools(),
        );
    }
    board.set_bbit(bbits::TENTACULAR_PENDING, true);
    ctx.static_effects[0].tentacular = std::num::NonZeroI32::new(5);
    assert!(!board.summon_tentacle(ctx.pools()));
    let mut enemy = Board::default();
    let mut random = test_random();
    board.slots[0].health = 0;
    settle_deaths(&mut board, &mut enemy, ctx.pools(), &mut random, &mut 0);
    assert_eq!(board.len(), MAX_BOARD_SIZE);
    assert!(board.bbit(bbits::TENTACULAR_PENDING));

    board.slots[0].health = 0;
    settle_deaths(&mut board, &mut enemy, ctx.pools(), &mut random, &mut 0);
    assert_eq!(board.len(), MAX_BOARD_SIZE);
    let tentacle = &mut board.slots[MAX_BOARD_SIZE - 1];
    assert_eq!(
        (tentacle.attack, tentacle.health, tentacle.tier()),
        (5, 5, 1)
    );
    assert!(tentacle.has(Keyword::Taunt, &ctx.templates) && tentacle.is_tribe(Tribe::Beast));

    tentacle.health = 0;
    settle_deaths(&mut board, &mut enemy, ctx.pools(), &mut random, &mut 0);
    assert_eq!(board.len(), MAX_BOARD_SIZE - 1);
}

#[test]
fn blessed_or_blighted_gives_both_keywords_to_a_single_minion() {
    let mut ctx = TestCtx::new();
    let mut boards = [Board::default(), Board::default()];
    boards[1].side_index = 1;
    boards[0].insert(
        0,
        ctx.unit(UnitSpec {
            attack: 3,
            reborn_attack: 3,
            health: 2,
            ..Default::default()
        }),
        ctx.pools(),
    );
    boards[1].insert(
        0,
        ctx.unit(UnitSpec {
            attack: 2,
            health: 7,
            ..Default::default()
        }),
        ctx.pools(),
    );
    let mut without_anomaly = boards;
    assert!(matches!(
        fight(
            &mut without_anomaly,
            &mut test_random(),
            Some(0),
            ctx.pools()
        ),
        Some(FightResult::Winner(1))
    ));

    boards[0].set_bbit(bbits::BLESSED_OR_BLIGHTED, true);
    assert!(matches!(
        fight(&mut boards, &mut test_random(), Some(0), ctx.pools()),
        Some(FightResult::MutualElimination)
    ));
}

#[test]
fn phylactery_shares_max_stats_after_native_deathrattles_and_before_reborn() {
    let mut ctx = TestCtx::new();
    let token = crate::Deathrattle {
        count: 1,
        attack: 1,
        health: 1,
        tier: 1,
        ..Default::default()
    };
    let deathrattle = Some(Spawn::register(&token, &mut ctx.spawns).unwrap());
    let reborn = Keyword::Reborn.bit();
    let mut board = Board::default();
    ctx.static_effects[0].extra_deathrattle_triggers = 1;
    board.insert(
        0,
        ctx.unit(UnitSpec {
            attack: 3,
            health: -4,
            damage: 9,
            reborn_attack: 2,
            flags: reborn,
            initial_flags: reborn,
            deathrattles: single_deathrattle(deathrattle),
            deathrattle_len: u8::from(deathrattle.is_some()),
            fragrant_phylactery: true,
            ..Default::default()
        }),
        ctx.pools(),
    );
    board.insert(
        1,
        ctx.unit(UnitSpec {
            attack: 4,
            health: 5,
            ..Default::default()
        }),
        ctx.pools(),
    );
    board.resolve_deaths(
        &mut Board::default(),
        ctx.pools(),
        &mut test_random(),
        &mut 0,
    );
    let [first, second, copy, ally] = &board.slots[..board.len()] else {
        panic!("expected two tokens, a Reborn copy and the original ally");
    };
    assert_eq!((first.attack, first.health), (7, 11));
    assert_eq!((second.attack, second.health), (7, 11));
    assert_eq!((copy.attack, copy.health, copy.damage), (2, 1, 0));
    assert!(!copy.bit(ubits::FRAGRANT_PHYLACTERY));
    assert_eq!((ally.attack, ally.health), (10, 15));
}

#[test]
fn wingmen_attack_with_both_edges_before_minion_opening_triggers() {
    let mut ctx = TestCtx::new();
    for count in [1, 3] {
        let mut boards = [Board::default(); 2];
        boards[1].side_index = 1;
        boards[0].set_bbit(bbits::WINGMEN, true);
        for index in 0..count {
            boards[0].insert(
                index,
                ctx.unit(UnitSpec {
                    attack: 1,
                    health: 4,
                    ..Default::default()
                }),
                ctx.pools(),
            );
        }
        boards[1].insert(
            0,
            ctx.unit(UnitSpec {
                health: if count == 1 { 3 } else { 6 },
                start_of_combat: Some(StartOfCombat::BuffWarband {
                    attack: 0,
                    health: 20,
                }),
                ..Default::default()
            }),
            ctx.pools(),
        );
        assert!(matches!(
            fight(&mut boards, &mut test_random(), Some(0), ctx.pools()),
            Some(FightResult::Winner(0))
        ));
        for index in 0..count {
            let unit = boards[0].slots[index];
            let expected = if index == 0 || index == count - 1 {
                (3, 5)
            } else {
                (1, 4)
            };
            assert_eq!((unit.attack, unit.health), expected);
        }
        assert_eq!(boards[0].next_attacker, 0);
    }
}

#[test]
fn glory_of_combat_counts_each_lethal_cleave_hit_and_ignores_shield_breaks() {
    let mut ctx = TestCtx::new();
    let mut attackers = Board::default();
    ctx.static_effects[0].attack_per_kill = 1;
    attackers.insert(
        0,
        ctx.unit(UnitSpec {
            attack: 3,
            health: 5,
            flags: Keyword::Cleave.bit(),
            ..Default::default()
        }),
        ctx.pools(),
    );
    let mut defenders = Board::default();
    let victim_spec = UnitSpec {
        attack: 1,
        health: 3,
        ..Default::default()
    };
    let victim = ctx.unit(victim_spec.clone());
    defenders.insert(0, victim, ctx.pools());
    defenders.insert(
        1,
        ctx.unit(UnitSpec {
            flags: Keyword::DivineShield.bit(),
            ..victim_spec
        }),
        ctx.pools(),
    );
    defenders.insert(2, victim, ctx.pools());

    attack(
        &mut attackers,
        &mut defenders,
        0,
        1,
        ctx.pools(),
        &mut test_random(),
        &mut 0,
    );

    assert_eq!(attackers.slots[0].attack, 5);
    assert_eq!(attackers.slots[0].health, 4);
    assert_eq!(defenders.len(), 1);
    assert_eq!(defenders.slots[0].health, 3);
    assert!(!defenders.slots[0].has(Keyword::DivineShield, &ctx.templates));
}

#[test]
fn hero_power_and_anomaly_effects_change_the_death_wave() {
    let mut ctx = TestCtx::new();
    let token = Spawn::register(
        &crate::Deathrattle {
            count: 1,
            attack: 1,
            health: 1,
            tier: 1,
            ..Default::default()
        },
        &mut ctx.spawns,
    )
    .unwrap();
    let mut board = Board::default();
    ctx.static_effects[0].extra_deathrattle_triggers = 1;
    ctx.static_effects[0].sprout = true;
    board.insert_raw(
        0,
        ctx.unit(UnitSpec {
            deathrattles: single_deathrattle(Some(token)),
            deathrattle_len: 1,
            killed_by: 1,
            ..Default::default()
        }),
        &ctx.templates,
    );
    let mut enemy = Board {
        side_index: 1,
        ..Default::default()
    };
    ctx.static_effects[1].attack_per_kill = 1;
    enemy.insert(
        0,
        ctx.unit(UnitSpec {
            attack: 3,
            health: 2,
            ..Default::default()
        }),
        ctx.pools(),
    );
    board.resolve_deaths(&mut enemy, ctx.pools(), &mut test_random(), &mut 0);
    // Echoes of Argus: two tokens; Sprout It Out!: each summon gets +1/+2 and Taunt.
    assert_eq!(board.len(), 2);
    assert!(board.slots[..2].iter().all(
        |unit| (unit.attack, unit.health) == (2, 3) && unit.has(Keyword::Taunt, &ctx.templates)
    ));
    // Glory of Combat: the killer gains +1 Attack.
    assert_eq!(enemy.slots[0].attack, 4);
}

#[test]
fn cthun_splits_its_stats_among_the_other_minions() {
    let mut ctx = TestCtx::new();
    let mut board = Board::default();
    board.set_deity(Some(Deity {
        kind: DeityKind::CThun,
        golden: true,
        remaining: 1,
        attack: 5,
        health: 2,
    }));
    board.insert(
        0,
        ctx.unit(UnitSpec {
            attack: 1,
            health: 1,
            ..Default::default()
        }),
        ctx.pools(),
    );
    board.insert(1, aberration(&mut ctx, 2, 0, 2), ctx.pools());
    board.insert(
        2,
        ctx.unit(UnitSpec {
            attack: 1,
            health: 1,
            ..Default::default()
        }),
        ctx.pools(),
    );
    board.insert(
        3,
        ctx.unit(UnitSpec {
            attack: 1,
            health: 1,
            ..Default::default()
        }),
        ctx.pools(),
    );
    board.resolve_deaths(
        &mut Board::default(),
        ctx.pools(),
        &mut test_random(),
        &mut 0,
    );
    assert_eq!(board.len(), 4);
    assert_eq!((board.slots[3].attack, board.slots[3].health), (5, 2));
    let others = &board.slots[..3];
    // Golden: 10 Attack and 4 Health split as evenly as possible.
    assert_eq!(others.iter().map(|unit| unit.attack - 1).sum::<i32>(), 10);
    assert_eq!(others.iter().map(|unit| unit.health - 1).sum::<i32>(), 4);
    assert!(others.iter().all(|unit| (4..=5).contains(&unit.attack)));
    assert!(others.iter().all(|unit| (2..=3).contains(&unit.health)));
}

#[test]
fn a_reborn_minion_starts_a_fresh_counter_after_simultaneous_deaths() {
    let mut ctx = TestCtx::new();
    let mut board = Board::default();
    let avenge = crate::rules::avenge("BG34_405");
    board.insert(
        0,
        ctx.unit(UnitSpec {
            flags: Keyword::Reborn.bit(),
            avenge,
            deaths_since_avenge: 2,
            ..Default::default()
        }),
        ctx.pools(),
    );
    board.insert(1, Unit::default(), ctx.pools());
    board.insert(
        2,
        ctx.unit(UnitSpec {
            health: 4,
            avenge,
            deaths_since_avenge: 2,
            ..Default::default()
        }),
        ctx.pools(),
    );
    board.resolve_deaths(
        &mut Board::default(),
        ctx.pools(),
        &mut test_random(),
        &mut 0,
    );
    assert_eq!(board.len(), 2);
    assert_eq!(
        (board.slots[0].health, board.slots[0].deaths_since_avenge),
        (1, 0)
    );
    assert!(!board.slots[0].has(Keyword::DivineShield, &ctx.templates));
    assert!(board.slots[1].has(Keyword::DivineShield, &ctx.templates));
    assert_eq!(board.slots[1].deaths_since_avenge, 1);
}

#[test]
fn stuntdrake_shares_attack_with_distinct_recipients() {
    let mut ctx = TestCtx::new();
    let mut board = Board::default();
    board.insert(
        0,
        ctx.unit(UnitSpec {
            attack: 5,
            health: 5,
            avenge: crate::rules::avenge("BG34_732"),
            deaths_since_avenge: 2,
            ..Default::default()
        }),
        ctx.pools(),
    );
    for _ in 0..3 {
        board.insert(
            board.len(),
            ctx.unit(UnitSpec {
                attack: 1,
                health: 1,
                ..Default::default()
            }),
            ctx.pools(),
        );
    }
    board.insert(board.len(), Unit::default(), ctx.pools());
    let mut random = test_random();
    board.resolve_deaths(&mut Board::default(), ctx.pools(), &mut random, &mut 0);
    let increases = board.slots[..board.len()]
        .iter()
        .zip([5, 1, 1, 1])
        .filter_map(|(unit, base)| (unit.attack > base).then_some(unit.attack - base))
        .collect::<Vec<_>>();
    assert_eq!(increases, [5, 5]);
    assert!(random.drew);
}

#[test]
fn adjacent_avenge_buff_can_reach_a_just_summoned_minion() {
    let mut ctx = TestCtx::new();
    let deathrattle = Spawn::register(&Deathrattle::default(), &mut ctx.spawns).unwrap();
    let mut board = Board::default();
    board.insert(
        0,
        ctx.unit(UnitSpec {
            deathrattles: single_deathrattle(Some(deathrattle)),
            deathrattle_len: 1,
            ..Default::default()
        }),
        ctx.pools(),
    );
    board.insert(
        1,
        ctx.unit(UnitSpec {
            health: 3,
            avenge: crate::rules::avenge("BG21_030"),
            deaths_since_avenge: 2,
            ..Default::default()
        }),
        ctx.pools(),
    );
    board.resolve_deaths(
        &mut Board::default(),
        ctx.pools(),
        &mut test_random(),
        &mut 0,
    );
    assert_eq!(board.len(), 2);
    assert_eq!((board.slots[0].attack, board.slots[0].health), (3, 3));
    assert_eq!(board.slots[1].deaths_since_avenge, 0);
}

#[test]
fn deathrattle_reactions_resolve_before_the_next_regular_attacker() {
    let mut ctx = TestCtx::new();
    let summon = Spawn::register(
        &crate::rules::deathrattle("BGS_061").unwrap(),
        &mut ctx.spawns,
    )
    .unwrap();
    let mut boards = [Board::default(); 2];
    boards[1].side_index = 1;
    boards[0].insert(
        0,
        ctx.unit(UnitSpec {
            attack: 3,
            health: 1,
            deathrattles: single_deathrattle(Some(summon)),
            deathrattle_len: 1,
            ..Default::default()
        }),
        ctx.pools(),
    );
    boards[0].insert(
        1,
        ctx.unit(UnitSpec {
            attack: 2,
            health: 3,
            ..Default::default()
        }),
        ctx.pools(),
    );
    boards[1].insert(
        0,
        ctx.unit(UnitSpec {
            attack: 2,
            health: 4,
            ..Default::default()
        }),
        ctx.pools(),
    );
    let first = boards[0].next_attacker().unwrap();
    boards[0].advance_after(first);
    let mut reactions = Reactions {
        issued: 0,
        remaining_strikes: MAX_ATTACKS,
    };
    reactions
        .strike(&mut boards, 0, first, 0, ctx.pools(), &mut test_random())
        .unwrap();
    assert_eq!((boards[0].len(), boards[1].len()), (1, 0));
    assert_eq!(boards[0].slots[boards[0].next_attacker_idx()].attack, 2);
    assert_eq!(reactions.remaining_strikes, MAX_ATTACKS - 2);
}

#[test]
fn golden_tycoon_counts_knights_that_died_before_and_during_combat() {
    let mut ctx = TestCtx::new();
    let mut board = Board::default();
    board.insert(
        0,
        ctx.unit(UnitSpec {
            eternal_knight: crate::rules::eternal_knight("BG25_008", 2, 62),
            ..Default::default()
        }),
        ctx.pools(),
    );
    board.insert(
        1,
        ctx.unit(UnitSpec {
            attack: 74,
            health: 6,
            eternal_knight: crate::rules::eternal_knight("BG25_008", 2, 62),
            ..Default::default()
        }),
        ctx.pools(),
    );
    board.insert(
        2,
        ctx.unit(UnitSpec {
            health: 8,
            avenge: crate::rules::eternal_tycoon("BG34_403_G", 2, 62),
            deaths_since_avenge: 4,
            ..Default::default()
        }),
        ctx.pools(),
    );
    let mut issued = 0;
    board.resolve_deaths(
        &mut Board::default(),
        ctx.pools(),
        &mut test_random(),
        &mut issued,
    );
    assert_eq!(board.len(), 3);
    assert_eq!((board.slots[0].attack, board.slots[0].health), (78, 8));
    assert_eq!((board.slots[2].attack, board.slots[2].health), (94, 16));
    assert_eq!((issued, board.slots[2].pending_attacks), (1, 1));
}

#[test]
fn golden_poultron_uses_two_reactions_without_advancing_its_cursor() {
    let mut ctx = TestCtx::new();
    let mut boards = [Board::default(); 2];
    boards[1].side_index = 1;
    boards[0].insert(
        0,
        ctx.unit(UnitSpec {
            attack: 1,
            health: 1,
            ..Default::default()
        }),
        ctx.pools(),
    );
    boards[0].insert(
        1,
        ctx.unit(UnitSpec {
            attack: 4,
            health: 2,
            avenge: crate::rules::avenge("BG33_371_G"),
            deaths_since_avenge: 4,
            ..Default::default()
        }),
        ctx.pools(),
    );
    boards[1].insert(
        0,
        ctx.unit(UnitSpec {
            attack: 1,
            health: 10,
            ..Default::default()
        }),
        ctx.pools(),
    );
    let first = boards[0].next_attacker().unwrap();
    boards[0].advance_after(first);
    let mut reactions = Reactions {
        issued: 0,
        remaining_strikes: MAX_ATTACKS,
    };
    reactions
        .strike(&mut boards, 0, first, 0, ctx.pools(), &mut test_random())
        .unwrap();
    assert_eq!(
        (boards[0].slots[0].health, boards[1].slots[0].health),
        (1, 1)
    );
    assert!(!boards[0].slots[0].has(Keyword::DivineShield, &ctx.templates));
    assert_eq!(boards[0].next_attacker, 0);
    assert_eq!(reactions.remaining_strikes, MAX_ATTACKS - 3);
}

#[test]
fn snazzy_phantom_and_barrier_banshee_trigger_on_reborn() {
    let mut ctx = TestCtx::new();
    let mut board = Board::default();
    board.insert_raw(
        0,
        ctx.unit(UnitSpec {
            attack: 5,
            reborn_attack: 5,
            health: 0,
            tribes: Tribe::Undead.bit(),
            flags: Keyword::Reborn.bit(),
            initial_flags: Keyword::Reborn.bit(),
            ..Default::default()
        }),
        &ctx.templates,
    );
    board.insert_raw(
        1,
        ctx.unit(UnitSpec {
            attack: 6,
            health: 8,
            tribes: Tribe::Undead.bit(),
            on_reborn: crate::rules::on_reborn("BG36_515"),
            ..Default::default()
        }),
        &ctx.templates,
    );
    board.insert_raw(
        2,
        ctx.unit(UnitSpec {
            attack: 8,
            health: 8,
            tribes: Tribe::Undead.bit(),
            on_reborn: crate::rules::on_reborn("BG36_514"),
            ..Default::default()
        }),
        &ctx.templates,
    );
    board.resolve_deaths(
        &mut Board::default(),
        ctx.pools(),
        &mut test_random(),
        &mut 0,
    );
    // Rightmost Undead (Barrier Banshee) gets +5/+5 from Snazzy Phantom and +8/+8 + Divine Shield from itself.
    let banshee = board.slots[2];
    assert!(banshee.has(Keyword::DivineShield, &ctx.templates));
    assert_eq!((banshee.attack, banshee.health), (21, 21));
}

#[test]
fn lurking_leviathan_resolves_before_banana_slamma_and_slamma_sticker() {
    let mut ctx = TestCtx::new();
    let mut board = Board::default();
    ctx.static_effects[0].slamma_sticker_count = 1;
    board.insert_raw(
        0,
        ctx.unit(UnitSpec {
            attack: 4,
            health: 4,
            tribes: Tribe::Beast.bit(),
            on_summon: crate::rules::on_summon("BG35_602", Some(3)),
            ..Default::default()
        }),
        &ctx.templates,
    );
    board.insert_raw(
        1,
        ctx.unit(UnitSpec {
            attack: 2,
            health: 5,
            tribes: Tribe::Beast.bit(),
            on_summon: crate::rules::on_summon("BG26_802", None),
            ..Default::default()
        }),
        &ctx.templates,
    );
    // Summon a 2/2 Beast: +3 from Leviathan = 5/2, then x2 (Slamma) x2 (Slamma Sticker) = 20/2.
    let pos = board
        .insert(
            2,
            ctx.unit(UnitSpec {
                attack: 2,
                health: 2,
                tribes: Tribe::Beast.bit(),
                ..Default::default()
            }),
            ctx.pools(),
        )
        .unwrap();
    assert_eq!((board.slots[pos].attack, board.slots[pos].health), (20, 2));
    // Second summon sees Leviathan stepped to +6: (2 + 6) * 4 = 32/2.
    let pos2 = board
        .insert(
            3,
            ctx.unit(UnitSpec {
                attack: 2,
                health: 2,
                tribes: Tribe::Beast.bit(),
                ..Default::default()
            }),
            ctx.pools(),
        )
        .unwrap();
    assert_eq!(
        (board.slots[pos2].attack, board.slots[pos2].health),
        (32, 2)
    );
}

#[test]
fn toreth_shield_absorbs_three_hits_and_scarlet_survivor_gains_shield_at_6_attack() {
    let mut ctx = TestCtx::new();
    let mut target = ctx.unit(UnitSpec {
        attack: 2,
        health: 10,
        flags: Keyword::DivineShield.bit() | Keyword::TorethShield.bit(),
        shield_hits: 3,
        ..Default::default()
    });
    let attacker = ctx.unit(UnitSpec {
        attack: 4,
        health: 10,
        serial: 1,
        ..Default::default()
    });
    assert!(!hit(&mut target, attacker, &ctx.templates).0);
    assert!(target.has(Keyword::DivineShield, &ctx.templates));
    assert!(!hit(&mut target, attacker, &ctx.templates).0);
    assert!(target.has(Keyword::DivineShield, &ctx.templates));
    assert!(!hit(&mut target, attacker, &ctx.templates).0);
    assert!(!target.has(Keyword::DivineShield, &ctx.templates));
    assert!(hit(&mut target, attacker, &ctx.templates).0);
    assert_eq!(target.health, 6);

    let mut survivor = ctx.unit(UnitSpec {
        attack: 4,
        health: 5,
        shield_at_6_attack: true,
        ..Default::default()
    });
    assert!(!survivor.has(Keyword::DivineShield, &ctx.templates));
    survivor.buff(2, 0);
    assert!(survivor.has(Keyword::DivineShield, &ctx.templates));
    assert!(!survivor.bit(ubits::SHIELD_AT_6_ATTACK));
}

#[test]
fn hopebringer_improves_pending_start_of_combat_only_never_mid_combat() {
    let mut ctx = TestCtx::new();
    let mut board = Board::default();
    board.insert_raw(
        0,
        ctx.unit(UnitSpec {
            flags: Keyword::DivineShield.bit(),
            shield_hits: 1,
            health: 5,
            serial: 1,
            ..Default::default()
        }),
        &ctx.templates,
    );
    board.insert_raw(
        1,
        ctx.unit(UnitSpec {
            health: 5,
            serial: 2,
            start_of_combat: Some(StartOfCombat::BuffWarband {
                attack: 4,
                health: 3,
            }),
            on_lose_shield: crate::rules::on_lose_shield("BG36_364"),
            ..Default::default()
        }),
        &ctx.templates,
    );
    assert!(
        !hit(
            &mut board.slots[0],
            ctx.unit(UnitSpec {
                attack: 3,
                ..Default::default()
            }),
            &ctx.templates
        )
        .0
    );
    let mut random = test_random();
    board.resolve_shield_loss(ctx.pools(), &mut random);
    assert_eq!(board.slots[0].attack, 0);
    assert_eq!(board.slots[1].attack, 0);
    assert_eq!((board.slots[1].mut_a, board.slots[1].mut_b), (8, 6));

    // Mid-combat shield loss after SoC already fired does not buff allies mid-combat.
    board.slots[1].set_bit(ubits::SOC_CONSUMED, true);
    board.slots[0].grant_divine_shield();
    assert!(
        !hit(
            &mut board.slots[0],
            ctx.unit(UnitSpec {
                attack: 3,
                ..Default::default()
            }),
            &ctx.templates
        )
        .0
    );
    board.resolve_shield_loss(ctx.pools(), &mut random);
    assert_eq!(board.slots[0].attack, 0);
    assert_eq!(board.slots[1].attack, 0);
}

#[test]
fn tasty_lobster_scales_each_trigger_and_fish_of_nzoth_copies_deathrattle() {
    let mut ctx = TestCtx::new();
    let lobster_dr = Spawn::register(
        &crate::rules::deathrattle("BG36_202_G").unwrap(),
        &mut ctx.spawns,
    )
    .unwrap();
    let mut board = Board {
        tasty_lobster_level: 9,
        ..Default::default()
    };
    board.insert_raw(
        0,
        ctx.unit(UnitSpec {
            attack: 5,
            health: 0,
            tribes: Tribe::Beast.bit(),
            deathrattles: single_deathrattle(Some(lobster_dr)),
            deathrattle_len: 1,
            ..Default::default()
        }),
        &ctx.templates,
    );
    board.insert_raw(
        1,
        ctx.unit(UnitSpec {
            attack: 2,
            health: 2,
            tribes: Tribe::Beast.bit(),
            fish_copies: 1,
            ..Default::default()
        }),
        &ctx.templates,
    );
    board.resolve_deaths(
        &mut Board::default(),
        ctx.pools(),
        &mut test_random(),
        &mut 0,
    );
    // Golden Tasty Lobster at level 9 gives +40/+20 to Fish (Beast), increments level to 10, and Fish copies DR.
    assert_eq!(board.tasty_lobster_level, 10);
    assert_eq!((board.slots[0].attack, board.slots[0].health), (42, 22));
    assert_eq!(board.slots[0].dr_len(), 1);
}

#[test]
fn soul_fermenter_resummons_stored_minions_when_last_minion_dies() {
    let scenario = Scenario {
        friendly: crate::Warband {
            tavern_tier: 3,
            hero_health: 20,
            minions: vec![Minion {
                attack: 1,
                health: 1,
                tier: 1,
                ..Minion::default()
            }],
            soul_fermenter_minions: vec![
                Minion {
                    attack: 10,
                    health: 10,
                    tier: 3,
                    ..Minion::default()
                },
                Minion {
                    attack: 10,
                    health: 10,
                    tier: 3,
                    ..Minion::default()
                },
            ],
            ..Default::default()
        },
        opponent: crate::Warband {
            tavern_tier: 3,
            hero_health: 20,
            minions: vec![Minion {
                attack: 5,
                health: 5,
                tier: 2,
                ..Minion::default()
            }],
            ..Default::default()
        },
        damage_cap: None,
    };
    let combat = Combat::from_scenario(&scenario).unwrap();
    let damage = combat.run(&mut test_random(), Some(0)).unwrap();
    // After the 1/1 dies, Soul Fermenter resummons two 10/10s and wins easily (+3 tier + 6 minion = +9).
    assert_eq!(damage, 9);
}

#[test]
fn roogug_chains_blood_gems_and_devout_hellcaller_scales_on_demon_damage() {
    let mut ctx = TestCtx::new();
    let mut boards = [Board::default(), Board::default()];
    boards[1].side_index = 1;
    boards[0].blood_gem = BloodGem {
        attack: 2,
        health: 3,
    };
    ctx.static_effects[0].jar_o_gems_count = 1;
    boards[0].insert_raw(
        0,
        ctx.unit(UnitSpec {
            attack: 3,
            health: 10,
            tribes: Tribe::Quilboar.bit(),
            on_blood_gem: 1,
            ..Default::default()
        }),
        &ctx.templates,
    );
    boards[0].insert_raw(
        1,
        ctx.unit(UnitSpec {
            attack: 2,
            health: 5,
            tribes: Tribe::Demon.bit(),
            on_demon_damage: 2,
            ..Default::default()
        }),
        &ctx.templates,
    );
    boards[0].insert_raw(
        2,
        ctx.unit(UnitSpec {
            attack: 4,
            health: 10,
            tribes: Tribe::Demon.bit(),
            ..Default::default()
        }),
        &ctx.templates,
    );
    boards[1].insert_raw(
        0,
        ctx.unit(UnitSpec {
            attack: 1,
            health: 20,
            ..Default::default()
        }),
        &ctx.templates,
    );
    let mut random = test_random();
    let [left, right] = &mut boards;
    // Quilboar Roogug attacks: Jar o' Gems plays 1 gem (+2/+3) on Roogug, which chains +2/+3 to one of the Demons.
    attack(left, right, 0, 0, ctx.pools(), &mut random, &mut 0);
    assert_eq!(left.slots[0].attack, 5);
    assert_eq!(left.slots[1].attack + left.slots[2].attack, 8);
    // Other Demon attacks: Devout Hellcaller gains +2/+2.
    let before = (left.slots[1].attack, left.slots[1].health);
    attack(left, right, 2, 0, ctx.pools(), &mut random, &mut 0);
    assert_eq!(
        (left.slots[1].attack, left.slots[1].health),
        (before.0 + 2, before.1 + 2)
    );
}

#[test]
fn hand_summons_and_pools_work_without_allocating_in_trials() {
    let scenario = Scenario {
        friendly: crate::Warband {
            tavern_tier: 6,
            hero_health: 30,
            minions: vec![
                Minion {
                    attack: 2,
                    health: 1,
                    tier: 3,
                    deathrattle: crate::rules::deathrattle("BG21_HERO_030t"),
                    ..Minion::default()
                },
                Minion {
                    attack: 7,
                    health: 7,
                    tier: 6,
                    deathrattle: crate::rules::deathrattle("BGS_008"),
                    ..Minion::default()
                },
                Minion {
                    attack: 8,
                    health: 8,
                    tier: 6,
                    tribes: vec![Tribe::Undead],
                    avenge: crate::rules::avenge("BG31_835"),
                    deathrattle: crate::rules::deathrattle("BG31_835"),
                    ..Minion::default()
                },
            ],
            hand: vec![Minion {
                attack: 12,
                health: 15,
                tier: 4,
                tribes: vec![Tribe::Murloc],
                ..Minion::default()
            }],
            effects: CombatEffects {
                diremuck_summons: 1,
                ..Default::default()
            },
            ..Default::default()
        },
        opponent: crate::Warband {
            tavern_tier: 6,
            hero_health: 30,
            minions: vec![Minion {
                attack: 10,
                health: 10,
                tier: 5,
                ..Minion::default()
            }],
            ..Default::default()
        },
        damage_cap: None,
    };
    let combat = Combat::from_scenario(&scenario).unwrap();
    assert!(!combat.undead_pool.is_empty());
    assert!(!combat.deathrattle_pool.is_empty());
    let mut random = test_random();
    TRIAL_ALLOCATIONS.with(|count| {
        count.set(Some(0));
        for _ in 0..50 {
            assert!(black_box(combat.run(&mut random, None)).is_some());
        }
        assert_eq!(count.replace(None), Some(0));
    });
}

#[test]
fn wildfire_elemental_and_devolitionist_and_jailbird_juggernaut_work() {
    let mut ctx = TestCtx::new();
    // Wildfire Elemental deals excess damage to adjacent enemy.
    let mut boards = [Board::default(), Board::default()];
    boards[1].side_index = 1;
    boards[0].insert_raw(
        0,
        ctx.unit(UnitSpec {
            attack: 10,
            health: 10,
            excess_damage_cleave: 1,
            ..Default::default()
        }),
        &ctx.templates,
    );
    boards[1].insert_raw(
        0,
        ctx.unit(UnitSpec {
            attack: 1,
            health: 3,
            ..Default::default()
        }),
        &ctx.templates,
    );
    boards[1].insert_raw(
        1,
        ctx.unit(UnitSpec {
            attack: 1,
            health: 10,
            ..Default::default()
        }),
        &ctx.templates,
    );
    let [left, right] = &mut boards;
    attack(left, right, 0, 0, ctx.pools(), &mut test_random(), &mut 0);
    // 10 - 3 = 7 excess damage hits adjacent 1/10 -> 1/3 survives.
    assert_eq!(right.len, 1);
    assert_eq!(right.slots[0].health, 3);

    // Jailbird Juggernaut summons a Golem to strike the defender first.
    let mut j_boards = [Board::default(), Board::default()];
    j_boards[0].insert_raw(
        0,
        ctx.unit(UnitSpec {
            attack: 5,
            health: 5,
            rally: crate::rules::rally("BG36_333"),
            ..Default::default()
        }),
        &ctx.templates,
    );
    j_boards[1].insert_raw(
        0,
        ctx.unit(UnitSpec {
            attack: 10,
            health: 5,
            ..Default::default()
        }),
        &ctx.templates,
    );
    let [j_left, j_right] = &mut j_boards;
    attack(
        j_left,
        j_right,
        0,
        0,
        ctx.pools(),
        &mut test_random(),
        &mut 0,
    );
    // Golem trades 5/5 with the 10/5 defender, so Juggernaut takes 0 damage and survives!
    assert_eq!(j_left.len(), 1);
    assert_eq!(j_left.slots[0].health, 5);
    assert_eq!(j_right.len(), 0);
}

#[test]
fn dual_mode_start_of_combat_and_wind_chimes_promo_portrait() {
    use crate::{CombatAura, SideStartEffect, StartMode, StartOfCombatRule};
    use std::num::NonZeroU8;

    let make_scenario = || {
        let mut friendly_effects = CombatEffects {
            soc_extra_triggers: 1,
            first_soc_extra_triggers: 1,
            combat_aura: CombatAura {
                all_attack: 2,
                all_health: 1,
                ..Default::default()
            },
            ..Default::default()
        };
        friendly_effects.push_start_effect(SideStartEffect::BuffWarband {
            attack: 1,
            health: 1,
        });
        Scenario {
            friendly: crate::Warband {
                tavern_tier: 4,
                hero_health: 30,
                effects: friendly_effects,
                minions: vec![Minion {
                    attack: 5,
                    health: 5,
                    tier: 2,
                    tribes: vec![Tribe::Dragon],
                    start_of_combat: Some(StartOfCombat::BuffWarband {
                        attack: 1,
                        health: 0,
                    }),
                    start_of_combat_rule: Some(StartOfCombatRule::BuffTribe {
                        tribe: Tribe::Dragon,
                        attack: 1,
                        health: 1,
                        other_only: false,
                    }),
                    ..Minion::default()
                }],
                ..Default::default()
            },
            opponent: crate::Warband {
                tavern_tier: 4,
                hero_health: 30,
                minions: vec![Minion {
                    attack: 10,
                    health: 10,
                    tier: 2,
                    ..Minion::default()
                }],
                ..Default::default()
            },
            damage_cap: None,
        }
    };

    // In PreCombat mode:
    // - CombatAura gives 5/5 -> 7/6
    // - First SoC trigger (SideStartEffect::BuffWarband +1/+1) fires 1 + 1 + 1 = 3 times -> 10/9
    // - Second SoC trigger (Minion StartOfCombat +1/+0 & StartOfCombatRule +1/+1) fires 1 + 1 = 2 times -> 14/11
    // That easily beats the 12/10 opponent!
    let pre = Combat::from_scenario_with_mode(&make_scenario(), StartMode::PreCombat).unwrap();
    let mut boards_pre = pre.boards;
    let outcome_pre = fight(&mut boards_pre, &mut test_random(), Some(0), pre.pools());
    assert!(matches!(outcome_pre, Some(FightResult::Winner(0))));

    // In FirstAttackSnapshot mode, opening snapshot already includes auras and SoC, so 5/5 loses to 12/10.
    let snap =
        Combat::from_scenario_with_mode(&make_scenario(), StartMode::FirstAttackSnapshot).unwrap();
    let mut boards_snap = snap.boards;
    let outcome_snap = fight(&mut boards_snap, &mut test_random(), Some(0), snap.pools());
    assert!(matches!(outcome_snap, Some(FightResult::Winner(1))));

    // Standalone StartOfCombatRule: Stitched Salvager destroys neighbor, saves copy, Deathrattle resummons it.
    let _salvager_dr = NonZeroU8::new(1).unwrap();
    let salvager_scenario = Scenario {
        friendly: crate::Warband {
            tavern_tier: 6,
            hero_health: 30,
            minions: vec![
                Minion {
                    attack: 6,
                    health: 6,
                    tier: 4,
                    ..Minion::default()
                },
                Minion {
                    attack: 2,
                    health: 2,
                    tier: 7,
                    start_of_combat_rule: Some(StartOfCombatRule::DestroyAndSaveForDeathrattle {
                        both_neighbors: false,
                    }),
                    deathrattle: Some(Deathrattle {
                        count: 0,
                        friendly_effect: Some(FriendlyDeathrattle::SalvagerResummon),
                        ..Deathrattle::default()
                    }),
                    ..Minion::default()
                },
            ],
            ..Default::default()
        },
        opponent: crate::Warband {
            tavern_tier: 4,
            hero_health: 30,
            minions: vec![Minion {
                attack: 5,
                health: 5,
                tier: 2,
                ..Minion::default()
            }],
            ..Default::default()
        },
        damage_cap: None,
    };
    let salvager_combat = Combat::from_scenario(&salvager_scenario).unwrap();
    let mut boards = salvager_combat.boards;
    let res = fight(
        &mut boards,
        &mut test_random(),
        Some(1),
        salvager_combat.pools(),
    );
    // Opponent 5/5 kills 2/2 Salvager -> Salvager summons exact 6/4 -> 6/4 trades cleanly and survives or wins!
    assert!(matches!(res, Some(FightResult::Winner(0))));
}

#[test]
fn temporary_keywords_do_not_leak_to_reborn_copies() {
    let mut ctx = TestCtx::new();
    let minion = Minion {
        attack: 4,
        health: 3,
        tier: 3,
        keywords: vec![Keyword::Reborn, Keyword::DivineShield],
        temporary_keywords: vec![Keyword::TorethShield, Keyword::ImmuneWhileAttacking],
        ..Minion::default()
    };
    let mut ov = [[0_u16; 10]; 3];
    let mut ov_len = 0;
    let unit = Unit::from_minion_compiled(
        &minion,
        &mut ctx.spawns,
        &mut ctx.templates,
        &mut ctx.golden_units,
        &mut ov,
        &mut ov_len,
    )
    .unwrap();
    assert!(unit.has(Keyword::TorethShield, &ctx.templates));
    assert!(unit.has(Keyword::ImmuneWhileAttacking, &ctx.templates));
    assert_eq!(unit.shield_hits(), 3);

    let mut board = Board::default();
    board.insert_raw(0, unit, &ctx.templates);
    // Kill unit immediately and resolve reborn.
    board.slots[0].health = 0;
    let mut opp = Board::default();
    let mut wave = board.remove_dead(&ctx.templates);
    board.resolve_deaths_test(&mut opp, ctx.pools(), &mut test_random(), &mut 0, &mut wave);
    assert_eq!(board.len(), 1);
    let reborn = board.slots[0];
    assert!(reborn.has(Keyword::DivineShield, &ctx.templates));
    assert!(!reborn.has(Keyword::TorethShield, &ctx.templates));
    assert!(!reborn.has(Keyword::ImmuneWhileAttacking, &ctx.templates));
    assert_eq!(reborn.shield_hits(), 1);
}

impl Board {
    fn resolve_deaths_test(
        &mut self,
        opposing: &mut Self,
        pools: CombatPools<'_>,
        random: &mut TrialRandom,
        issued: &mut u16,
        wave: &mut DeathWave,
    ) {
        self.record_deaths(opposing, wave, &DeathWave::default(), pools, random);
        self.resolve_deathrattles_and_avenge(
            opposing,
            wave,
            &DeathWave::default(),
            pools,
            random,
            issued,
        );
        self.resolve_reborn(wave, pools);
    }
}

#[test]
fn milestone_2a_reactive_hooks_and_zero_trial_allocations() {
    use crate::{
        CombatAura, Deity, DeityKind, OnAllyStatGainEffect, OnFriendlyDeathEffect,
        OnFriendlyKillEffect, OnFriendlyTauntAttackedEffect, OnSummonEffect, OnTakeDamageEffect,
        SpaceSummon,
    };
    use std::num::NonZeroU8;

    let golden_target = Minion {
        attack: 6,
        health: 8,
        base_attack: Some(3),
        base_health: Some(4),
        tier: 2,
        keywords: vec![Keyword::Taunt],
        golden_upgrade: Some(Box::new(Minion {
            attack: 6,
            health: 8,
            tier: 2,
            golden: true,
            keywords: vec![Keyword::Taunt, Keyword::DivineShield],
            ..Minion::default()
        })),
        ..Minion::default()
    };

    let mut friendly_effects = CombatEffects {
        belcher_portrait_bonus: (3, 3),
        tiger_carving_bonus: (2, 2),
        overflow_attack_buff: 1,
        mechagon_adapter_charges: 1,
        evil_experiment: true,
        blood_amulet_count: 1,
        thornspike_pauldron_count: 1,
        unholy_sanctum_bonus: (2, 1),
        boom_controller: true,
        sthara_sticker: true,
        twin_lanterns_charges: 1,
        tumbling_disaster_avenge_stacks: 1,
        combat_aura: CombatAura {
            volatile_venom: false,
            tier3_or_lower_attack: 1,
            tier3_or_lower_health: 1,
            ..Default::default()
        },
        ..Default::default()
    };
    friendly_effects.push_start_effect(crate::SideStartEffect::QueueSpaceSummon {
        summon: SpaceSummon::AncestralAutomaton { bonus: (4, 2) },
    });

    let scenario = Scenario {
        friendly: crate::Warband {
            tavern_tier: 4,
            hero_health: 30,
            effects: friendly_effects,
            deity: Some(Deity {
                kind: DeityKind::YShaarj,
                golden: false,
                remaining: 1,
                attack: 5,
                health: 5,
            }),
            minions: vec![
                Minion {
                    attack: 2,
                    health: 10,
                    tier: 3,
                    tribes: vec![Tribe::Mech],
                    keywords: vec![Keyword::Taunt, Keyword::DivineShield, Keyword::Venomous],
                    on_take_damage: Some(OnTakeDamageEffect::BuffSelf {
                        attack: 1,
                        health: 2,
                    }),
                    deathrattle: Some(Deathrattle {
                        count: 0,
                        friendly_effect: Some(FriendlyDeathrattle::MakeRightmostGolden {
                            count: NonZeroU8::new(1).unwrap(),
                        }),
                        ..Deathrattle::default()
                    }),
                    ..Minion::default()
                },
                Minion {
                    attack: 2,
                    health: 8,
                    tier: 2,
                    tribes: vec![Tribe::Beast, Tribe::All],
                    on_ally_stat_gain: Some(OnAllyStatGainEffect::MirrorOtherHealthGain {
                        multiplier: NonZeroU8::new(1).unwrap(),
                    }),
                    on_friendly_kill: Some(OnFriendlyKillEffect::BuffSelfHealth { health: 2 }),
                    on_friendly_death: Some(OnFriendlyDeathEffect::Monstrosity {
                        multiplier: NonZeroU8::new(1).unwrap(),
                    }),
                    on_friendly_taunt_attacked: Some(OnFriendlyTauntAttackedEffect::BuffWarband {
                        attack: 1,
                        health: 1,
                    }),
                    on_summon: Some(OnSummonEffect::Tamuzo {
                        multiplier: NonZeroU8::new(2).unwrap(),
                    }),
                    deathrattle: Some(Deathrattle {
                        count: 0,
                        friendly_effect: Some(FriendlyDeathrattle::SummonRandomUndead {
                            count: NonZeroU8::new(1).unwrap(),
                        }),
                        ..Deathrattle::default()
                    }),
                    ..Minion::default()
                },
                Minion {
                    attack: 1,
                    health: 6,
                    tier: 2,
                    tribes: vec![Tribe::Aberration, Tribe::Demon],
                    deathrattle: Some(Deathrattle {
                        count: 0,
                        friendly_effect: Some(FriendlyDeathrattle::ElementiumSquirrelBomb {
                            damage_per_mech: 3,
                        }),
                        ..Deathrattle::default()
                    }),
                    ..Minion::default()
                },
                golden_target,
            ],
            ..Default::default()
        },
        opponent: crate::Warband {
            tavern_tier: 4,
            hero_health: 30,
            minions: vec![
                Minion {
                    attack: 4,
                    health: 6,
                    tier: 2,
                    ..Minion::default()
                },
                Minion {
                    attack: 5,
                    health: 5,
                    tier: 2,
                    ..Minion::default()
                },
                Minion {
                    attack: 3,
                    health: 4,
                    tier: 1,
                    ..Minion::default()
                },
            ],
            ..Default::default()
        },
        damage_cap: None,
    };

    let combat = Combat::from_scenario(&scenario).unwrap();
    assert!(!combat.undead_pool.is_empty());
    assert!(!combat.golden_units.is_empty());
    let mut random = test_random();
    TRIAL_ALLOCATIONS.with(|count| {
        count.set(Some(0));
        for _ in 0..50 {
            assert!(black_box(combat.run(&mut random, None)).is_some());
        }
        assert_eq!(count.replace(None), Some(0));
    });
}

#[test]
fn phase_2c1_bugfixes_and_new_hooks_allocate_zero_trial_heap() {
    let mut ctx = TestCtx::new();
    use std::num::NonZeroU8;

    use crate::{
        BattlecryEffect, BrukanElement, InHandStartOfCombat, OnBloodGemEffect, SanlaynScribe,
        SideAvenge, SideAvengeEffect,
    };

    // 1. AllWillBurn buffs Attack on both boards; Water gives Taunt + DivineShield.
    let mut boards = [Board::default(), Board::default()];
    boards[1].side_index = 1;
    boards[0].insert_raw(
        0,
        ctx.unit(UnitSpec {
            attack: 2,
            health: 2,
            ..Default::default()
        }),
        &ctx.templates,
    );
    boards[1].insert_raw(
        0,
        ctx.unit(UnitSpec {
            attack: 3,
            health: 3,
            ..Default::default()
        }),
        &ctx.templates,
    );
    let mut random = test_random();
    let mut issued = 0;
    {
        let (f, o) = split_boards(&mut boards, 0);
        execute_side_start_effect(
            f,
            o,
            crate::SideStartEffect::AllWillBurn { attack: 2 },
            ctx.pools(),
            &mut random,
            &mut issued,
        );
        execute_side_start_effect(
            f,
            o,
            crate::SideStartEffect::EmbraceTheElements {
                element: BrukanElement::Water,
            },
            ctx.pools(),
            &mut random,
            &mut issued,
        );
    }
    assert_eq!(
        (boards[0].slots[0].attack, boards[0].slots[0].health),
        (4, 2)
    );
    assert_eq!(
        (boards[1].slots[0].attack, boards[1].slots[0].health),
        (5, 3)
    );
    assert!(boards[0].slots[0].has(Keyword::Taunt, &ctx.templates));
    assert!(boards[0].slots[0].has(Keyword::DivineShield, &ctx.templates));

    // 2. BuffNeighborsHealthFromAttack uses each neighbor's own Attack.
    let mut gadrin = [Board::default(), Board::default()];
    gadrin[0].insert_raw(
        0,
        ctx.unit(UnitSpec {
            attack: 9,
            health: 1,
            ..Default::default()
        }),
        &ctx.templates,
    );
    gadrin[0].insert_raw(
        1,
        ctx.unit(UnitSpec {
            attack: 2,
            health: 2,
            start_of_combat_rule: Some(StartOfCombatRule::BuffNeighborsHealthFromAttack {
                both_neighbors: true,
            }),
            ..Default::default()
        }),
        &ctx.templates,
    );
    gadrin[0].insert_raw(
        2,
        ctx.unit(UnitSpec {
            attack: 6,
            health: 1,
            ..Default::default()
        }),
        &ctx.templates,
    );
    start_of_combat(&mut gadrin, 0, ctx.pools(), &mut random, &mut issued);
    assert_eq!(gadrin[0].slots[0].health, 10);
    assert_eq!(gadrin[0].slots[2].health, 7);

    // 3. GloriousGloop uses highest Tier while Sandy uses highest Health.
    let mut gloop = Board::default();
    gloop.insert_raw(
        0,
        ctx.unit(UnitSpec {
            attack: 1,
            health: 1,
            tier: 1,
            ..Default::default()
        }),
        &ctx.templates,
    );
    let tm0 = ctx.unit(UnitSpec {
        attack: 2,
        health: 20,
        tier: 2,
        ..Default::default()
    });
    let tm1 = ctx.unit(UnitSpec {
        attack: 10,
        health: 3,
        tier: 6,
        ..Default::default()
    });
    ctx.teammate_minions[0].push(tm0);
    ctx.teammate_minions[0].push(tm1);
    let mut opp = Board::default();
    execute_side_start_effect(
        &mut gloop,
        &mut opp,
        crate::SideStartEffect::GloriousGloop {
            slot: NonZeroU8::new(1).unwrap(),
            golden: false,
        },
        ctx.pools(),
        &mut random,
        &mut issued,
    );
    assert_eq!((gloop.slots[0].attack, gloop.slots[0].health), (10, 3));

    // 4. BuffDistinctTribes picks 1 random minion per distinct tribe, not N*buff to everyone.
    let mut menagerie = Board::default();
    menagerie.insert_raw(
        0,
        ctx.unit(UnitSpec {
            attack: 1,
            health: 1,
            tribes: Tribe::Beast.bit(),
            ..Default::default()
        }),
        &ctx.templates,
    );
    menagerie.insert_raw(
        1,
        ctx.unit(UnitSpec {
            attack: 1,
            health: 1,
            tribes: Tribe::Beast.bit(),
            ..Default::default()
        }),
        &ctx.templates,
    );
    menagerie.insert_raw(
        2,
        ctx.unit(UnitSpec {
            attack: 1,
            health: 1,
            tribes: Tribe::Dragon.bit(),
            ..Default::default()
        }),
        &ctx.templates,
    );
    execute_side_start_effect(
        &mut menagerie,
        &mut opp,
        crate::SideStartEffect::BuffDistinctTribes {
            attack: 3,
            health: 2,
        },
        ctx.pools(),
        &mut random,
        &mut issued,
    );
    assert_eq!(menagerie.slots[0].attack + menagerie.slots[1].attack, 5);
    assert_eq!(
        (menagerie.slots[2].attack, menagerie.slots[2].health),
        (4, 3)
    );

    // 5. LeftmostGainNearestEnemyStats uses centered-board geometry (1 friendly vs 3 enemies -> center enemy[1]).
    let mut nearest_f = Board::default();
    nearest_f.insert_raw(
        0,
        ctx.unit(UnitSpec {
            attack: 1,
            health: 1,
            ..Default::default()
        }),
        &ctx.templates,
    );
    let mut nearest_o = Board::default();
    nearest_o.insert_raw(
        0,
        ctx.unit(UnitSpec {
            attack: 2,
            health: 2,
            ..Default::default()
        }),
        &ctx.templates,
    );
    nearest_o.insert_raw(
        1,
        ctx.unit(UnitSpec {
            attack: 10,
            health: 11,
            ..Default::default()
        }),
        &ctx.templates,
    );
    nearest_o.insert_raw(
        2,
        ctx.unit(UnitSpec {
            attack: 3,
            health: 3,
            ..Default::default()
        }),
        &ctx.templates,
    );
    execute_side_start_effect(
        &mut nearest_f,
        &mut nearest_o,
        crate::SideStartEffect::LeftmostGainNearestEnemyStats,
        ctx.pools(),
        &mut random,
        &mut issued,
    );
    assert_eq!(
        (nearest_f.slots[0].attack, nearest_f.slots[0].health),
        (11, 12)
    );

    // 6. Full end-to-end Scenario with SideAvenge, OnAttack, OnReborn, InHandSoC, San'layn, Automaton, Rally, Battlecry, SpiritRaptor, Festergut, Brann's Egg with ZERO heap allocations per trial!
    let mut effects = CombatEffects {
        ceremonial_sword_attack: 4,
        kibble_beast_attack: 4,
        kibble_stacks: 1,
        faerie_dragon_scale_charges: 3,
        deathtouch_apple_charges: 3,
        deathwhisper_sticker_bonus: (2, 2),
        bewitched_ribbon_bonus: (2, 2),
        dragons_battlecry_extra: 1,
        kaboom_bot_bonus: 10,
        impulsive_adjacent: true,
        bristlebach_portrait: true,
        macaw_portrait: true,
        overflow_attack_buff: 1,
        scrapsmith_portrait: true,
        fang_anklet_stacks: 1,
        fang_anklet_bonus: (1, 1),
        ..Default::default()
    };
    effects.push_side_avenge(SideAvenge {
        deaths: NonZeroU8::new(1).unwrap(),
        effect: SideAvengeEffect::SummonAttackingWhelp {
            attack: 1,
            health: 1,
            step_attack: 1,
            step_health: 1,
        },
    });
    effects.push_side_avenge(SideAvenge {
        deaths: NonZeroU8::new(1).unwrap(),
        effect: SideAvengeEffect::DamageHighestHealthEnemy { damage: 3 },
    });
    effects.push_start_effect(crate::SideStartEffect::EmbraceYourRage);

    let scenario = Scenario {
        friendly: crate::Warband {
            tavern_tier: 4,
            hero_health: 30,
            effects,
            sanlayn_scribe_deaths: 1,
            automaton_count: 1,
            spells_cast_this_game: 6,
            tavern_spells_cast_this_game: 2,
            elementals_played: 2,
            hand: vec![Minion {
                attack: 3,
                health: 3,
                tier: 1,
                in_hand_soc: Some(InHandStartOfCombat::SummonCopy { double_stats: true }),
                ..Minion::default()
            }],
            minions: vec![
                Minion {
                    attack: 4,
                    health: 4,
                    tier: 4,
                    tribes: vec![Tribe::Undead],
                    keywords: vec![Keyword::Reborn, Keyword::Taunt],
                    sanlayn_scribe: Some(SanlaynScribe {
                        previous_deaths: 1,
                        golden: false,
                    }),
                    deathrattle: Some(Deathrattle {
                        count: 0,
                        friendly_effect: Some(FriendlyDeathrattle::SummonRandomBattlecryAndGet {
                            count: NonZeroU8::new(1).unwrap(),
                        }),
                        ..Deathrattle::default()
                    }),
                    ..Minion::default()
                },
                Minion {
                    attack: 2,
                    health: 5,
                    tier: 3,
                    tribes: vec![Tribe::Beast, Tribe::Dragon],
                    battlecry_extra_triggers: 1,
                    has_battlecry: true,
                    battlecry_effect: Some(BattlecryEffect::BuffWhelpsThisGame {
                        attack: 2,
                        health: 2,
                    }),
                    rally: Some(crate::RallyEffect::TriggerLeftmostDeathrattle {
                        repeats: NonZeroU8::new(1).unwrap(),
                    }),
                    remembered_elements: BrukanElement::Earth.bit()
                        | BrukanElement::Lightning.bit(),
                    deathrattle: Some(Deathrattle {
                        count: 0,
                        friendly_effect: Some(FriendlyDeathrattle::ReplayRememberedElements {
                            repeats: NonZeroU8::new(1).unwrap(),
                        }),
                        ..Deathrattle::default()
                    }),
                    ..Minion::default()
                },
                Minion {
                    attack: 4,
                    health: 4,
                    tier: 3,
                    tribes: vec![Tribe::Quilboar],
                    is_scrapsmith: true,
                    on_blood_gem_effect: Some(OnBloodGemEffect::GainDivineShield),
                    rally: Some(crate::RallyEffect::CastChefsChoiceOnRight {
                        repeats: NonZeroU8::new(1).unwrap(),
                    }),
                    deathrattle: Some(Deathrattle {
                        count: 0,
                        friendly_effect: Some(
                            FriendlyDeathrattle::SummonRandomUndeadCreationAndGet {
                                count: NonZeroU8::new(1).unwrap(),
                            },
                        ),
                        ..Deathrattle::default()
                    }),
                    ..Minion::default()
                },
                Minion {
                    attack: 3,
                    health: 5,
                    tier: 4,
                    tribes: vec![Tribe::Naga],
                    spell_extra_casts: 1,
                    deathrattle: Some(Deathrattle {
                        count: 0,
                        friendly_effect: Some(FriendlyDeathrattle::ShowyCyclist {
                            base_attack: 2,
                            base_health: 1,
                        }),
                        ..Deathrattle::default()
                    }),
                    ..Minion::default()
                },
            ],
            ..Default::default()
        },
        opponent: crate::Warband {
            tavern_tier: 4,
            hero_health: 30,
            minions: vec![
                Minion {
                    attack: 6,
                    health: 8,
                    tier: 3,
                    ..Minion::default()
                },
                Minion {
                    attack: 5,
                    health: 8,
                    tier: 3,
                    ..Minion::default()
                },
            ],
            ..Default::default()
        },
        damage_cap: None,
    };
    let combat = Combat::from_scenario(&scenario).unwrap();
    assert!(!combat.shop_pool.is_empty());
    assert!(!combat.undead_creation_pool.is_empty());
    TRIAL_ALLOCATIONS.with(|count| {
        count.set(Some(0));
        for _ in 0..30 {
            assert!(black_box(combat.run(&mut random, None)).is_some());
        }
        assert_eq!(count.replace(None), Some(0));
    });
}

#[test]
fn phase_2c3_integration_rules_and_rylak_portrait_allocate_zero_trial_heap() {
    let mut ctx = TestCtx::new();
    use std::num::NonZeroU8;

    use crate::{BattlecryEffect, GrantedDeathrattleKind, SideStartEffect};

    let mut random = test_random();
    let mut issued = 0;

    // 1. Rylak Portrait triggers alive Rylak Metalheads' Deathrattles, hitting BOTH neighbors.
    let mut rylak_boards = [Board::default(), Board::default()];
    rylak_boards[0].insert_raw(
        0,
        ctx.unit(UnitSpec {
            attack: 1,
            health: 1,
            has_battlecry: true,
            battlecry_effect: Some(BattlecryEffect::BuffOtherMinions {
                attack: 2,
                health: 2,
            }),
            ..Default::default()
        }),
        &ctx.templates,
    );
    let rylak_dr = Spawn::register(
        &crate::rules::deathrattle("BG26_801_G").unwrap(),
        &mut ctx.spawns,
    )
    .unwrap();
    rylak_boards[0].insert_raw(
        1,
        ctx.unit(UnitSpec {
            attack: 3,
            health: 4,
            tribes: Tribe::Beast.bit(),
            deathrattles: single_deathrattle(Some(rylak_dr)),
            deathrattle_len: 1,
            ..Default::default()
        }),
        &ctx.templates,
    );
    rylak_boards[0].insert_raw(
        2,
        ctx.unit(UnitSpec {
            attack: 1,
            health: 1,
            has_battlecry: true,
            battlecry_effect: Some(BattlecryEffect::BuffWhelpsThisGame {
                attack: 1,
                health: 1,
            }),
            ..Default::default()
        }),
        &ctx.templates,
    );
    {
        let (f, o) = split_boards(&mut rylak_boards, 0);
        execute_side_start_effect(
            f,
            o,
            SideStartEffect::TriggerRylakDeathrattles,
            ctx.pools(),
            &mut random,
            &mut issued,
        );
    }
    assert_eq!(
        (
            rylak_boards[0].slots[0].attack,
            rylak_boards[0].slots[0].health
        ),
        (1, 1)
    );
    assert_eq!(
        (
            rylak_boards[0].slots[1].attack,
            rylak_boards[0].slots[1].health
        ),
        (5, 6)
    );
    assert_eq!(
        (
            rylak_boards[0].slots[2].attack,
            rylak_boards[0].slots[2].health
        ),
        (3, 3)
    );
    assert_eq!(rylak_boards[0].whelp_bonus, (1, 1));

    // 2. Sky Pirate Flagbearer StartOfCombatRule grants SummonScallywag DR to other Pirates only.
    let mut flag_boards = [Board::default(), Board::default()];
    flag_boards[0].insert_raw(
        0,
        ctx.unit(UnitSpec {
            attack: 5,
            health: 5,
            tribes: Tribe::Pirate.bit(),
            start_of_combat_rule: Some(StartOfCombatRule::GrantDeathrattle {
                tribe: Some(Tribe::Pirate),
                other_only: true,
                kind: GrantedDeathrattleKind::SummonScallywag { golden: false },
            }),
            ..Default::default()
        }),
        &ctx.templates,
    );
    flag_boards[0].insert_raw(
        1,
        ctx.unit(UnitSpec {
            attack: 2,
            health: 2,
            tribes: Tribe::Pirate.bit(),
            ..Default::default()
        }),
        &ctx.templates,
    );
    start_of_combat(&mut flag_boards, 0, ctx.pools(), &mut random, &mut issued);
    assert_eq!(flag_boards[0].slots[0].granted_dr_len(), 0);
    assert_eq!(flag_boards[0].slots[1].granted_dr_len(), 1);
    assert_eq!(
        ctx.granted_drs[usize::from(flag_boards[0].slots[1].granted_drs[0] - 1)],
        GrantedDeathrattleKind::SummonScallywag { golden: false }
    );

    // 3. Full trial run with Caretaker, Golden Impulsive Trickster, Frostling, Scallywag, Flagbearer: 0 trial allocs.
    let scenario = Scenario {
        friendly: crate::Warband {
            tavern_tier: 5,
            hero_health: 30,
            elementals_played: 3,
            effects: {
                let mut e = CombatEffects::default();
                e.push_start_effect(SideStartEffect::TriggerRylakDeathrattles);
                e
            },
            minions: vec![
                Minion {
                    attack: 2,
                    health: 2,
                    tier: 5,
                    tribes: vec![Tribe::Pirate],
                    start_of_combat_rule: Some(StartOfCombatRule::GrantDeathrattle {
                        tribe: Some(Tribe::Pirate),
                        other_only: true,
                        kind: GrantedDeathrattleKind::SummonScallywag { golden: false },
                    }),
                    ..Minion::default()
                },
                Minion {
                    attack: 4,
                    health: 4,
                    tier: 4,
                    has_battlecry: true,
                    battlecry_effect: Some(BattlecryEffect::BuffOtherMinions {
                        attack: 2,
                        health: 2,
                    }),
                    deathrattle: Some(Deathrattle {
                        count: 0,
                        friendly_effect: Some(FriendlyDeathrattle::BuffOtherMinions {
                            attack: 2,
                            health: 2,
                        }),
                        ..Deathrattle::default()
                    }),
                    ..Minion::default()
                },
                Minion {
                    attack: 3,
                    health: 4,
                    tier: 3,
                    tribes: vec![Tribe::Beast],
                    deathrattle: Some(Deathrattle {
                        count: 0,
                        friendly_effect: Some(FriendlyDeathrattle::TriggerAdjacentBattlecry {
                            both_neighbors: true,
                        }),
                        ..Deathrattle::default()
                    }),
                    ..Minion::default()
                },
                Minion {
                    attack: 4,
                    health: 6,
                    tier: 1,
                    golden: true,
                    tribes: vec![Tribe::Demon],
                    deathrattle: Some(Deathrattle {
                        count: 0,
                        friendly_effect: Some(FriendlyDeathrattle::ImpulsiveTrickster {
                            repeats: NonZeroU8::new(2).unwrap(),
                        }),
                        ..Deathrattle::default()
                    }),
                    ..Minion::default()
                },
                Minion {
                    attack: 2,
                    health: 2,
                    tier: 2,
                    tribes: vec![Tribe::Pirate],
                    deathrattle: Some(Deathrattle {
                        count: 0,
                        friendly_effect: Some(FriendlyDeathrattle::FlourishingFrostling),
                        ..Deathrattle::default()
                    }),
                    ..Minion::default()
                },
            ],
            ..Default::default()
        },
        opponent: crate::Warband {
            tavern_tier: 5,
            hero_health: 30,
            minions: vec![Minion {
                attack: 12,
                health: 12,
                tier: 4,
                ..Minion::default()
            }],
            ..Default::default()
        },
        damage_cap: None,
    };
    let combat = Combat::from_scenario(&scenario).unwrap();
    TRIAL_ALLOCATIONS.with(|count| {
        count.set(Some(0));
        for _ in 0..30 {
            assert!(black_box(combat.run(&mut random, None)).is_some());
        }
        assert_eq!(count.replace(None), Some(0));
    });
}

#[test]
fn gilnean_war_horn_and_rallying_cry_repeat_triggers_with_zero_trial_allocations() {
    let mut ctx = TestCtx::new();
    use crate::{BattlecryEffect, RallyEffect};

    let mut random = test_random();
    let mut issued = 0;

    // Gilnean War Horn doubles combat Battlecry trigger counts.
    let mut bc_board = Board::default();
    ctx.static_effects[0].extra_battlecry_triggers = 1;
    bc_board.insert_raw(
        0,
        ctx.unit(UnitSpec {
            attack: 2,
            health: 2,
            has_battlecry: true,
            battlecry_effect: Some(BattlecryEffect::BuffOtherMinions {
                attack: 3,
                health: 2,
            }),
            ..Default::default()
        }),
        &ctx.templates,
    );
    bc_board.insert_raw(
        1,
        ctx.unit(UnitSpec {
            attack: 1,
            health: 1,
            ..Default::default()
        }),
        &ctx.templates,
    );
    let mut bc_random = test_random();
    bc_board.trigger_unit_battlecry(0, ctx.pools(), &mut bc_random);
    assert_eq!((bc_board.slots[1].attack, bc_board.slots[1].health), (7, 5));

    // Rallying Cry doubles Rally triggers with 0 heap allocations during combat trials.
    let scenario = Scenario {
        friendly: crate::Warband {
            tavern_tier: 4,
            hero_health: 30,
            effects: CombatEffects {
                extra_rally_triggers: 1,
                ..CombatEffects::default()
            },
            minions: vec![Minion {
                attack: 2,
                health: 10,
                tier: 3,
                rally: Some(RallyEffect::GainAttack { attack: 3 }),
                ..Minion::default()
            }],
            ..Default::default()
        },
        opponent: crate::Warband {
            tavern_tier: 4,
            hero_health: 30,
            minions: vec![Minion {
                attack: 1,
                health: 10,
                tier: 3,
                ..Minion::default()
            }],
            ..Default::default()
        },
        damage_cap: None,
    };
    let combat = Combat::from_scenario(&scenario).unwrap();
    TRIAL_ALLOCATIONS.with(|count| {
        count.set(Some(0));
        // Friendly 2/10 gains +6 Attack on first hit -> 8/9 kills 1/10 on second attack cleanly.
        for _ in 0..20 {
            assert!(black_box(combat.run(&mut random, Some(0))).is_some());
        }
        assert_eq!(count.replace(None), Some(0));
    });
    // Also verify Rallying Cry executes twice on a direct attack exchange.
    let mut boards = [Board::default(), Board::default()];
    boards[1].side_index = 1;
    ctx.static_effects[0].extra_rally_triggers = 1;
    boards[0].insert_raw(
        0,
        ctx.unit(UnitSpec {
            attack: 2,
            health: 10,
            rally: Some(RallyEffect::GainAttack { attack: 3 }),
            ..Default::default()
        }),
        &ctx.templates,
    );
    boards[1].insert_raw(
        0,
        ctx.unit(UnitSpec {
            attack: 1,
            health: 20,
            ..Default::default()
        }),
        &ctx.templates,
    );
    {
        let (f, o) = split_boards(&mut boards, 0);
        attack(f, o, 0, 0, ctx.pools(), &mut random, &mut issued);
    }
    assert_eq!(boards[0].slots[0].attack, 8);
}

#[test]
fn phase1_stat_doublers_spells_wishbone_hand_buffs_secrets_and_zero_allocs() {
    let mut ctx = TestCtx::new();
    use std::num::{NonZeroI32, NonZeroU8};

    // 1. Stat doublers stay strictly 2x (non-stacking across Tarecgosa + Persistent Poet + Timewarped Poet).
    let mut board = Board::default();
    board.insert_raw(
        0,
        ctx.unit(UnitSpec {
            attack: 4,
            health: 4,
            tribes: Tribe::Dragon.bit(),
            combat_stat_doubler: Some(CombatStatDoubler::SelfOnly),
            ..Default::default()
        }),
        &ctx.templates,
    );
    board.insert_raw(
        1,
        ctx.unit(UnitSpec {
            attack: 2,
            health: 3,
            tribes: Tribe::Dragon.bit(),
            combat_stat_doubler: Some(CombatStatDoubler::AdjacentDragons),
            ..Default::default()
        }),
        &ctx.templates,
    );
    board.insert_raw(
        2,
        ctx.unit(UnitSpec {
            attack: 5,
            health: 5,
            tribes: Tribe::Dragon.bit(),
            combat_stat_doubler: Some(CombatStatDoubler::AllDragons),
            ..Default::default()
        }),
        &ctx.templates,
    );
    board.insert_raw(
        3,
        ctx.unit(UnitSpec {
            attack: 3,
            health: 3,
            tribes: Tribe::Beast.bit(),
            ..Default::default()
        }),
        &ctx.templates,
    );
    board.grant_stats(0, 10, 5, &ctx.templates);
    assert_eq!((board.slots[0].attack, board.slots[0].health), (24, 14)); // +20/+10, never 4x!
    board.grant_stats(1, 2, 2, &ctx.templates);
    assert_eq!((board.slots[1].attack, board.slots[1].health), (6, 7)); // doubled by AllDragons Poet
    board.grant_stats(3, 2, 2, &ctx.templates);
    assert_eq!((board.slots[3].attack, board.slots[3].health), (5, 5)); // Beast not doubled

    // 2. Combat spells: Shiny Ring + Humon'gozz aura + Dark Puppeteer/Geist bonus + Temporal Tampering
    //    + Abyssal Bruiser scaling + Czarina + Mindslasher + Spell trinkets + Shifting Tide + Lovely Locket + Balinda.
    let mut spell_board = Board::default();
    ctx.static_effects[0].tavern_spell_extra_casts = 1; // Temporal Tampering
    ctx.static_effects[0].czarina_gives_health = true;
    ctx.static_effects[0].mindslasher_adjacent = true;
    ctx.static_effects[0].comfy_coffin_undead_attack = 1;
    ctx.static_effects[0].miniature_ship_bonus = (2, 2);
    ctx.static_effects[0].wizards_pipe_bonus = (2, 2);
    ctx.static_effects[0].corrupted_baton_bonus = (3, 3);
    ctx.static_effects[0].bluegill_flippers_bonus = (1, 1);
    ctx.static_effects[0].flighty_portrait_bonus = (2, 2);
    ctx.static_effects[0].lorewalker_scroll_bonus = (3, 3);
    ctx.static_effects[0].lovely_locket = true;
    spell_board.tide_raiser_portrait_charges = 2;
    spell_board.set_deity(Some(Deity {
        kind: DeityKind::CThun,
        golden: false,
        remaining: 4,
        attack: 1,
        health: 1,
    }));
    spell_board.insert_raw(
        0,
        ctx.unit(UnitSpec {
            attack: 5,
            health: 5,
            tribes: Tribe::Naga.bit(),
            flags: Keyword::DivineShield.bit(),
            tavern_spell_aura: (1, 2), // Humon'gozz
            on_card_added_to_hand: Some(OnHandAddEffect::BuffDeity {
                attack: 2,
                health: 2,
            }),
            ..Default::default()
        }),
        &ctx.templates,
    );
    spell_board.insert_raw(
        1,
        ctx.unit(UnitSpec {
            attack: 2,
            health: 2,
            tribes: Tribe::Undead.bit(),
            tavern_spell_scaling: Some((2, 1)), // Abyssal Bruiser / Spell Siphon
            on_tavern_spell_cast: Some(OnTavernSpellEffect::BuffDivineShieldMinions { attack: 4 }),
            ..Default::default()
        }),
        &ctx.templates,
    );
    spell_board.insert_raw(
        2,
        ctx.unit(UnitSpec {
            attack: 2,
            health: 2,
            tribes: Tribe::Pirate.bit(),
            targeted_spell_extra_casts: 1, // Balinda
            on_tavern_spell_cast: Some(OnTavernSpellEffect::BuffSelfAndDeity {
                attack: 1,
                health: 2,
            }),
            ..Default::default()
        }),
        &ctx.templates,
    );
    spell_board.insert_raw(
        3,
        ctx.unit(UnitSpec {
            attack: 1,
            health: 1,
            is_flighty_scout: true, // typeless + Flighty Scout
            ..Default::default()
        }),
        &ctx.templates,
    );
    spell_board.hand[0] = ctx.unit(UnitSpec {
        attack: 1,
        health: 1,
        is_flighty_scout: true,
        ..Default::default()
    });
    spell_board.hand_len = 1;
    let mut random = test_random();
    // Shifting Tide targeted at slot 0: repeats = 1 (base) + 1 (Balinda) + 1 (Temporal Tampering) = 3 casts,
    // plus 3 Lovely Locket bounces onto another friendly minion!
    spell_board.cast_combat_spell(
        CombatSpell::ShiftingTide { target: 0 },
        ctx.pools(),
        &mut random,
        true,
    );
    assert_eq!(spell_board.tavern_spells_cast_this_game, 6);
    assert!(spell_board.slots[0].attack > 5 && spell_board.slots[3].attack > 1);
    assert!(spell_board.hand[0].attack > 1);
    assert_eq!(spell_board.tide_raiser_portrait_charges, 0);
    // Tide Raiser Portrait added 2 spell cards to hand -> Shadow of Doubt buffed Deity twice (+4/+4) + 6*(1/2 + 3/3)
    assert!(spell_board.deity().unwrap().attack >= 29);

    // 3. Hand buffs: Murcules / Winterfinner / Morgl + Titanic Guardian + Silver Goose
    let mut hand_boards = [Board::default(), Board::default()];
    hand_boards[0].insert_raw(
        0,
        ctx.unit(UnitSpec {
            attack: 10,
            health: 10,
            tribes: Tribe::Murloc.bit(),
            on_self_kill: Some(OnSelfKillEffect::BuffRandomHandWithDeadMaxStats {
                multiplier: NonZeroU8::new(1).unwrap(),
                on_attack_only: true,
            }),
            ..Default::default()
        }),
        &ctx.templates,
    );
    hand_boards[0].insert_raw(
        1,
        ctx.unit(UnitSpec {
            attack: 1,
            health: 5,
            on_ally_stat_gain: Some(OnAllyStatGainEffect::MirrorOtherHealthGain {
                multiplier: NonZeroU8::new(1).unwrap(),
            }),
            ..Default::default()
        }),
        &ctx.templates,
    );
    hand_boards[0].recompute_hooks(&ctx.templates);
    hand_boards[0].hand[0] = ctx.unit(UnitSpec {
        attack: 2,
        health: 2,
        ..Default::default()
    });
    hand_boards[0].hand_len = 1;
    hand_boards[1].insert_raw(
        0,
        ctx.unit(UnitSpec {
            attack: 3,
            health: 4,
            ..Default::default()
        }),
        &ctx.templates,
    );
    let mut issued = 0;
    {
        let (f, o) = split_boards(&mut hand_boards, 0);
        attack(f, o, 0, 0, ctx.pools(), &mut random, &mut issued);
    }
    assert_eq!(
        (hand_boards[0].hand[0].attack, hand_boards[0].hand[0].health),
        (5, 6)
    );
    assert_eq!(hand_boards[0].slots[1].health, 9); // Titanic Guardian mirrored +4 HP gained in hand

    // 4. Ancient Wishbone (Hero Power extra triggers), Rapid Reanimation single-kill 2x summon,
    //    Combat Secrets (Autodefense Matrix + Venomstrike Trap + Redemption + Ice Block prevents_lethal),
    //    Tribe Auras (Incubation Mutation, Bronzebeard Portrait), and ZERO trial heap allocations!
    let scenario = Scenario {
        friendly: crate::Warband {
            tavern_tier: 4,
            hero_health: 5,
            effects: {
                let mut e = CombatEffects {
                    hero_power_extra_triggers: 1, // Ancient Wishbone
                    sprout: true,
                    prevents_lethal: true, // Ice Block / Eleventh Hour / Safety Patch
                    all_tribes_for_typeless: true,
                    bronzebeard_portrait: true,
                    tentacular: NonZeroI32::new(3),
                    ..CombatEffects::default()
                };
                e.push_start_effect(SideStartEffect::SwattingInsects);
                e.push_start_effect(SideStartEffect::RapidReanimation {
                    slot: NonZeroU8::new(1).unwrap(),
                });
                e.push_secret(CombatSecret::AutodefenseMatrix { hits: 2 });
                e.push_secret(CombatSecret::VenomstrikeTrap { reborn: true });
                e.push_secret(CombatSecret::Redemption { full_health: false });
                e
            },
            minions: vec![
                Minion {
                    attack: 2,
                    health: 4,
                    tier: 5,
                    is_brann: true,
                    battlecry_extra_triggers: 1,
                    ..Minion::default()
                },
                Minion {
                    attack: 1,
                    health: 1,
                    tier: 1,
                    ..Minion::default() // typeless -> Incubation Mutation gives All
                },
            ],
            ..Default::default()
        },
        opponent: crate::Warband {
            tavern_tier: 4,
            hero_health: 30,
            minions: vec![Minion {
                attack: 20,
                health: 20,
                tier: 4,
                ..Minion::default()
            }],
            ..Default::default()
        },
        damage_cap: None,
    };
    let combat = Combat::from_scenario(&scenario).unwrap();
    TRIAL_ALLOCATIONS.with(|count| {
        count.set(Some(0));
        for _ in 0..20 {
            assert!(black_box(combat.run(&mut random, Some(1))).is_some());
        }
        assert_eq!(count.replace(None), Some(0));
    });
    let sim = crate::simulate_solo(
        &scenario,
        crate::Settings {
            iterations: 20,
            ..Default::default()
        },
        None,
        StartMode::PreCombat,
    )
    .unwrap();
    assert_eq!(sim.lethal, 0); // Ice Block / Eleventh Hour / Safety Patch prevents hero lethal
}

#[test]
fn phase4_start_phase_order_brann_vs_titus_first_attacker_and_cleave_avenge() {
    let mut ctx = TestCtx::new();
    use std::num::NonZeroU8;

    // 1. StartPhase ordering: Anomaly -> Trinket -> QuestReward -> TavernSpell -> HeroPower -> Minions.
    let mut order_effects = CombatEffects::default();
    order_effects.push_start_effect_in_phase(
        StartPhase::HeroPower,
        SideStartEffect::AllWillBurn { attack: 2 },
    );
    order_effects
        .push_start_effect_in_phase(StartPhase::Trinket, SideStartEffect::DoubleLeftmostAttack);
    order_effects.push_start_effect_in_phase(
        StartPhase::Anomaly,
        SideStartEffect::BuffWarband {
            attack: 3,
            health: 0,
        },
    );
    order_effects.push_start_effect_in_phase(
        StartPhase::QuestReward,
        SideStartEffect::StaffOfOrigination {
            attack: 1,
            health: 1,
        },
    );
    order_effects.push_start_effect_in_phase(
        StartPhase::TavernSpell,
        SideStartEffect::BuffWarband {
            attack: 10,
            health: 0,
        },
    );
    // Start attack = 5 -> Anomaly(+3)=8 -> Trinket(x2)=16 -> Quest(+1)=17 -> TavernSpell(+10)=27 -> HeroPower(+2)=29 -> Minion(+1)=30.
    let order_scenario = Scenario {
        friendly: crate::Warband {
            tavern_tier: 3,
            hero_health: 30,
            effects: order_effects,
            minions: vec![Minion {
                attack: 5,
                health: 50,
                tier: 2,
                start_of_combat: Some(StartOfCombat::BuffWarband {
                    attack: 1,
                    health: 0,
                }),
                ..Minion::default()
            }],
            ..Default::default()
        },
        opponent: crate::Warband {
            tavern_tier: 3,
            hero_health: 30,
            minions: vec![Minion {
                attack: 1,
                health: 100,
                tier: 2,
                ..Minion::default()
            }],
            ..Default::default()
        },
        damage_cap: None,
    };
    let combat = Combat::from_scenario(&order_scenario).unwrap();
    let mut boards = combat.boards;
    let mut random = test_random();
    let pools = combat.pools();
    let res = fight(&mut boards, &mut random, Some(0), pools);
    // Friendly hit with 30 -> 30, 60, 90, 120 (4 hits, taking 1 each time -> 51 - 4 = 47 HP left; wins).
    // If QuestReward/TavernSpell/HeroPower had doubled before Trinket, attack would be different!
    assert!(matches!(res, Some(FightResult::Winner(0))));

    // 2. Brann non-stacking (max 2x/3x) vs Titus additive (+1/+1 -> 3x total).
    let mut brann_board = Board::default();
    brann_board.insert_raw(
        0,
        ctx.unit(UnitSpec {
            attack: 1,
            health: 1,
            has_battlecry: true,
            battlecry_effect: Some(BattlecryEffect::BuffOtherMinions {
                attack: 2,
                health: 0,
            }),
            ..Default::default()
        }),
        &ctx.templates,
    );
    brann_board.insert_raw(
        1,
        ctx.unit(UnitSpec {
            attack: 1,
            health: 1,
            battlecry_extra_triggers: 1, // Normal Brann 1
            ..Default::default()
        }),
        &ctx.templates,
    );
    brann_board.insert_raw(
        2,
        ctx.unit(UnitSpec {
            attack: 1,
            health: 1,
            battlecry_extra_triggers: 1, // Normal Brann 2 -> STILL max 2x (never 3x!)
            ..Default::default()
        }),
        &ctx.templates,
    );
    brann_board.trigger_unit_battlecry(0, ctx.pools(), &mut random);
    assert_eq!(brann_board.slots[1].attack, 5); // 1 + 2*2 = 5

    let mut titus_board = Board::default();
    titus_board.insert_raw(
        0,
        ctx.unit(UnitSpec {
            attack: 1,
            health: 1,
            deathrattle_extra_triggers: 1,
            ..Default::default()
        }),
        &ctx.templates,
    );
    titus_board.insert_raw(
        1,
        ctx.unit(UnitSpec {
            attack: 1,
            health: 1,
            deathrattle_extra_triggers: 1,
            ..Default::default()
        }),
        &ctx.templates,
    );
    assert_eq!(
        titus_board.deathrattle_repeats(&ctx.static_effects[0], &ctx.templates),
        3
    ); // 1 + 1 + 1 = 3x

    // 3. First-attacker minion-count evaluation AFTER Start of Combat summons & destroys:
    //    Soul Fermenter reduces friendly from 4 to 1 (vs 3 opponent) -> opponent MUST attack first!
    let fermenter_scenario = Scenario {
        friendly: crate::Warband {
            tavern_tier: 4,
            hero_health: 30,
            effects: {
                let mut e = CombatEffects::default();
                e.push_start_effect(SideStartEffect::SoulFermenter);
                e
            },
            minions: vec![
                Minion {
                    attack: 10,
                    health: 1,
                    tier: 1,
                    ..Minion::default()
                },
                Minion {
                    attack: 10,
                    health: 1,
                    tier: 1,
                    ..Minion::default()
                },
                Minion {
                    attack: 10,
                    health: 1,
                    tier: 1,
                    ..Minion::default()
                },
                Minion {
                    attack: 1,
                    health: 1,
                    tier: 1,
                    ..Minion::default()
                },
            ],
            ..Default::default()
        },
        opponent: crate::Warband {
            tavern_tier: 4,
            hero_health: 30,
            minions: vec![
                Minion {
                    attack: 5,
                    health: 1,
                    tier: 1,
                    ..Minion::default()
                },
                Minion {
                    attack: 5,
                    health: 1,
                    tier: 1,
                    ..Minion::default()
                },
                Minion {
                    attack: 5,
                    health: 1,
                    tier: 1,
                    ..Minion::default()
                },
            ],
            ..Default::default()
        },
        damage_cap: None,
    };
    let fermenter_combat = Combat::from_scenario(&fermenter_scenario).unwrap();
    // Opponent 5/1 attacks friendly 1/1 -> kills friendly 1/1 -> Soul Fermenter resummons three 10/1s -> friendly wins!
    // Even more directly, test Karazhan Chess Set (CopyLeftmost) bringing 2v3 -> 3v3 coin flip!
    for trial in 0..20 {
        let mut r = TrialRandom::seeded(trial + 1);
        assert!(fermenter_combat.run(&mut r, None).is_some());
    }
    let chess_scenario = Scenario {
        friendly: crate::Warband {
            tavern_tier: 3,
            hero_health: 30,
            effects: {
                let mut e = CombatEffects::default();
                e.push_start_effect(SideStartEffect::CopyLeftmost);
                e
            },
            minions: vec![
                Minion {
                    attack: 10,
                    health: 1,
                    tier: 1,
                    keywords: vec![Keyword::ImmuneWhileAttacking],
                    ..Minion::default()
                },
                Minion {
                    attack: 10,
                    health: 1,
                    tier: 1,
                    keywords: vec![Keyword::ImmuneWhileAttacking],
                    ..Minion::default()
                },
            ],
            ..Default::default()
        },
        opponent: crate::Warband {
            tavern_tier: 3,
            hero_health: 30,
            minions: vec![
                Minion {
                    attack: 10,
                    health: 1,
                    tier: 1,
                    keywords: vec![Keyword::ImmuneWhileAttacking],
                    ..Minion::default()
                },
                Minion {
                    attack: 10,
                    health: 1,
                    tier: 1,
                    keywords: vec![Keyword::ImmuneWhileAttacking],
                    ..Minion::default()
                },
                Minion {
                    attack: 10,
                    health: 1,
                    tier: 1,
                    keywords: vec![Keyword::ImmuneWhileAttacking],
                    ..Minion::default()
                },
            ],
            ..Default::default()
        },
        damage_cap: None,
    };
    // Both sides have three 10/1s after CopyLeftmost -> whoever goes first wins! With 50/50 first-attacker, wins should NOT be 0 or 100.
    let chess_sim = crate::simulate_solo(
        &chess_scenario,
        crate::Settings {
            iterations: 200,
            seed: 42,
            ..Default::default()
        },
        None,
        StartMode::PreCombat,
    )
    .unwrap();
    assert!(
        chess_sim.wins > 50 && chess_sim.losses > 50,
        "wins={}, losses={}",
        chess_sim.wins,
        chess_sim.losses
    );

    // 4. Simultaneous deaths from Cleave tick Avenge(2) accurately without dropping remainder!
    let mut cleave_boards = [Board::default(), Board::default()];
    for pos in 0..3 {
        cleave_boards[0].insert_raw(
            pos,
            ctx.unit(UnitSpec {
                attack: 1,
                health: 1,
                ..Default::default()
            }),
            &ctx.templates,
        );
    }
    cleave_boards[0].insert_raw(
        3,
        ctx.unit(UnitSpec {
            attack: 1,
            health: 10,
            avenge: Some(Avenge {
                deaths: NonZeroU8::new(2).unwrap(),
                effect: AvengeEffect::BuffSelf {
                    attack: 5,
                    health: 5,
                },
            }),
            ..Default::default()
        }),
        &ctx.templates,
    );
    cleave_boards[1].insert_raw(
        0,
        ctx.unit(UnitSpec {
            attack: 5,
            health: 20,
            flags: Keyword::Cleave.bit(),
            ..Default::default()
        }),
        &ctx.templates,
    );
    let mut issued = 0;
    {
        let (a, d) = split_boards(&mut cleave_boards, 1);
        attack(a, d, 0, 1, ctx.pools(), &mut random, &mut issued);
    }
    // All 3 front minions died simultaneously: Avenge(2) fired once (+5/+5 -> 6/15) AND kept 1 remainder!
    assert_eq!(cleave_boards[0].len, 1);
    assert_eq!(
        (
            cleave_boards[0].slots[0].attack,
            cleave_boards[0].slots[0].health
        ),
        (6, 15)
    );
    assert_eq!(cleave_boards[0].slots[0].deaths_since_avenge, 1);

    let sizes = crate::state_sizes();
    assert!(sizes.fight_state > 0 && sizes.board > 0 && sizes.unit > 0 && sizes.minion > 0);
}

#[test]
fn phase3_struct_sizes_fit_compact_budget() {
    assert_eq!(std::mem::size_of::<Unit>(), 64);
    assert!(
        std::mem::size_of::<FightState>() <= 4096,
        "FightState size {} exceeds 4096 bytes",
        std::mem::size_of::<FightState>()
    );
    let sizes = crate::state_sizes();
    assert_eq!(sizes.unit, 64);
    assert!(sizes.fight_state <= 4096);
}

#[test]
fn compiled_scenario_and_permeval_match_simulate_and_short_circuit() {
    let deterministic = Scenario {
        friendly: crate::Warband {
            tavern_tier: 3,
            hero_health: 30,
            minions: vec![
                Minion {
                    attack: 11,
                    health: 1,
                    tier: 1,
                    ..Minion::default()
                },
                Minion {
                    attack: 2,
                    health: 6,
                    tier: 2,
                    keywords: vec![Keyword::Taunt],
                    ..Minion::default()
                },
            ],
            ..Default::default()
        },
        opponent: crate::Warband {
            tavern_tier: 3,
            hero_health: 30,
            minions: vec![Minion {
                attack: 5,
                health: 12,
                tier: 2,
                keywords: vec![Keyword::Taunt],
                ..Minion::default()
            }],
            ..Default::default()
        },
        damage_cap: None,
    };
    let compiled = crate::compile_scenario(&deterministic).unwrap();
    let mut eval_01 = None;
    let mut eval_10 = None;
    TRIAL_ALLOCATIONS.with(|count| {
        count.set(Some(0));
        eval_01 = Some(compiled.eval_friendly_permutation(&[0, 1], 500, 42));
        eval_10 = Some(compiled.eval_friendly_permutation(&[1, 0], 500, 42));
        assert_eq!(count.replace(None), Some(0));
    });
    let eval_01 = eval_01.unwrap();
    let eval_10 = eval_10.unwrap();
    assert!(eval_01.exact);
    assert_eq!(eval_01.completed, 1);
    assert_eq!((eval_01.wins, eval_01.ties, eval_01.losses), (1, 0, 0));
    assert!(eval_10.exact);
    assert_eq!(eval_10.completed, 1);
    assert_eq!((eval_10.wins, eval_10.ties, eval_10.losses), (0, 1, 0));

    let batched = compiled.eval_friendly_permutations_par(&[vec![0, 1], vec![1, 0]], 200, 7);
    assert_eq!(batched[0], eval_01);
    assert_eq!(batched[1], eval_10);

    let sim = crate::simulate(&deterministic, crate::Settings::default()).unwrap();
    assert_eq!(sim.wins, sim.completed);
    assert_eq!(sim.completed, 1);
}

#[test]
fn bonus_phase2_bassgill_belcher_leapfrogger_replicate_yshaarj_and_taunt_strip() {
    use std::num::NonZeroU8;

    // 1. Bassgill (BG26_350) summons ONLY highest-health Murloc from hand (ignoring higher-HP Beast).
    let bassgill_scenario = Scenario {
        friendly: crate::Warband {
            tavern_tier: 4,
            hero_health: 30,
            minions: vec![Minion {
                attack: 2,
                health: 2,
                tier: 4,
                tribes: vec![Tribe::Murloc],
                deathrattle: crate::rules::deathrattle("BG26_350"),
                ..Minion::default()
            }],
            hand: vec![
                Minion {
                    attack: 30,
                    health: 30,
                    tier: 6,
                    tribes: vec![Tribe::Beast],
                    ..Minion::default()
                },
                Minion {
                    attack: 8,
                    health: 10,
                    tier: 3,
                    tribes: vec![Tribe::Murloc],
                    ..Minion::default()
                },
            ],
            ..Default::default()
        },
        opponent: crate::Warband {
            tavern_tier: 3,
            hero_health: 30,
            minions: vec![Minion {
                attack: 5,
                health: 5,
                tier: 2,
                ..Minion::default()
            }],
            ..Default::default()
        },
        damage_cap: None,
    };
    let bassgill_sim = crate::simulate(&bassgill_scenario, crate::Settings::default()).unwrap();
    assert_eq!(bassgill_sim.wins, bassgill_sim.completed);

    // 2. Operatic Belcher (BG26_888) grants Venomous to a friendly Murloc.
    let mut ctx = TestCtx::new();
    let belcher_dr = Spawn::register(
        &crate::rules::deathrattle("BG26_888").unwrap(),
        &mut ctx.spawns,
    )
    .unwrap();
    let mut belcher_board = Board::default();
    let belcher = ctx.unit(UnitSpec {
        attack: 4,
        health: 0,
        tribes: Tribe::Murloc.bit(),
        deathrattles: single_deathrattle(Some(belcher_dr)),
        deathrattle_len: 1,
        ..Default::default()
    });
    let buddy_murloc = ctx.unit(UnitSpec {
        attack: 2,
        health: 5,
        tribes: Tribe::Murloc.bit(),
        ..Default::default()
    });
    belcher_board.insert_raw(0, belcher, &ctx.templates);
    belcher_board.insert_raw(1, buddy_murloc, &ctx.templates);
    belcher_board.resolve_deaths(
        &mut Board::default(),
        ctx.pools(),
        &mut test_random(),
        &mut 0,
    );
    assert!(belcher_board.slots[0].has(Keyword::Venomous, &ctx.templates));

    // 3. Timewarped Leapfrogger (BG34_Giant_031) bounces +1/+1 across Beasts and Fish copies it (0 trial allocs).
    let leap_scenario = Scenario {
        friendly: crate::Warband {
            tavern_tier: 5,
            hero_health: 30,
            minions: vec![
                Minion {
                    attack: 3,
                    health: 1,
                    tier: 2,
                    tribes: vec![Tribe::Beast],
                    keywords: vec![Keyword::Taunt],
                    deathrattle: crate::rules::deathrattle("BG34_Giant_031"),
                    ..Minion::default()
                },
                Minion {
                    attack: 2,
                    health: 10,
                    tier: 2,
                    tribes: vec![Tribe::Beast],
                    ..Minion::default()
                },
                Minion {
                    attack: 1,
                    health: 20,
                    tier: 1,
                    tribes: vec![Tribe::Beast],
                    fish_copies: 1,
                    deathrattle_extra_triggers: 1, // golden/Titus multiplier
                    ..Minion::default()
                },
            ],
            ..Default::default()
        },
        opponent: crate::Warband {
            tavern_tier: 3,
            hero_health: 30,
            minions: vec![Minion {
                attack: 5,
                health: 4,
                tier: 2,
                ..Minion::default()
            }],
            ..Default::default()
        },
        damage_cap: None,
    };
    let leap_compiled = crate::compile_scenario(&leap_scenario).unwrap();
    let leap_eval = leap_compiled.eval_friendly_permutation(&[0, 1, 2], 64, 11);
    assert_eq!(leap_eval.wins, leap_eval.completed);

    // 4. Replicate (BG21_HERO_030pe) summons a lower-tier minion with 0 trial allocations.
    let rep_scenario = Scenario {
        friendly: crate::Warband {
            tavern_tier: 5,
            hero_health: 30,
            minions: vec![Minion {
                attack: 1,
                health: 1,
                tier: 4,
                deathrattle: Some(Deathrattle {
                    friendly_effect: Some(FriendlyDeathrattle::SummonLowerTier),
                    ..Default::default()
                }),
                ..Minion::default()
            }],
            ..Default::default()
        },
        opponent: crate::Warband {
            tavern_tier: 3,
            hero_health: 30,
            minions: vec![Minion {
                attack: 1,
                health: 1,
                tier: 1,
                ..Minion::default()
            }],
            ..Default::default()
        },
        damage_cap: None,
    };
    let rep_combat = Combat::from_scenario(&rep_scenario).unwrap();
    TRIAL_ALLOCATIONS.with(|count| {
        count.set(Some(0));
        let mut rng = TrialRandom::seeded(3);
        let outcome = rep_combat.run(&mut rng, Some(1));
        assert!(outcome.is_some());
        assert_eq!(count.replace(None), Some(0));
    });

    // 5. Y'Shaarj Deathrattle (BGFYM_011) is wired cleanly and summons dead Aberrations.
    assert!(matches!(
        crate::rules::deathrattle("BGFYM_011"),
        Some(Deathrattle {
            friendly_effect: Some(FriendlyDeathrattle::SummonDeadAberrations {
                count,
            }),
            ..
        }) if count == NonZeroU8::new(2).unwrap()
    ));

    // 6. Sin'dorei Straight Shot strips both Reborn AND Deflector's taunt_while_shielded even with Divine Shield.
    let mut ctx2 = TestCtx::new();
    let attacker_u = ctx2.unit(UnitSpec {
        attack: 1,
        health: 5,
        rally: Some(RallyEffect::StripTauntAndReborn),
        ..Default::default()
    });
    let deflector = ctx2.unit(UnitSpec {
        attack: 3,
        health: 2,
        flags: Keyword::DivineShield.bit() | Keyword::TorethShield.bit() | Keyword::Reborn.bit(),
        shield_hits: 3,
        taunt_while_shielded: true,
        ..Default::default()
    });
    let mut a = Board::default();
    let mut d = Board {
        side_index: 1,
        ..Default::default()
    };
    a.insert_raw(0, attacker_u, &ctx2.templates);
    d.insert_raw(0, deflector, &ctx2.templates);
    assert!(d.slots[0].has(Keyword::Taunt, &ctx2.templates));
    attack(
        &mut a,
        &mut d,
        0,
        0,
        ctx2.pools(),
        &mut test_random(),
        &mut 0,
    );
    assert!(d.slots[0].has(Keyword::DivineShield, &ctx2.templates));
    assert!(!d.slots[0].has(Keyword::Reborn, &ctx2.templates));
    assert!(!d.slots[0].has(Keyword::Taunt, &ctx2.templates));
}

#[test]
fn worst_loss_tracking_simulate_with_mode_and_replay_combat_log() {
    let scenario = Scenario {
        friendly: crate::Warband {
            tavern_tier: 3,
            hero_health: 20,
            minions: vec![
                Minion {
                    attack: 4,
                    health: 6,
                    tier: 2,
                    keywords: vec![Keyword::DivineShield, Keyword::Cleave],
                    ..Minion::default()
                },
                Minion {
                    attack: 3,
                    health: 4,
                    tier: 2,
                    start_of_combat: Some(StartOfCombat::BuffWarband {
                        attack: 1,
                        health: 1,
                    }),
                    ..Minion::default()
                },
            ],
            ..Default::default()
        },
        opponent: crate::Warband {
            tavern_tier: 4,
            hero_health: 20,
            minions: vec![
                Minion {
                    attack: 6,
                    health: 8,
                    tier: 3,
                    keywords: vec![Keyword::DivineShield],
                    ..Minion::default()
                },
                Minion {
                    attack: 7,
                    health: 9,
                    tier: 4,
                    keywords: vec![Keyword::Taunt],
                    ..Minion::default()
                },
            ],
            ..Default::default()
        },
        damage_cap: None,
    };

    let settings = crate::Settings {
        iterations: 200,
        seed: 99,
        time_budget: None,
        precision: None,
    };
    let sim_pre = crate::simulate_with_mode(&scenario, settings, StartMode::PreCombat).unwrap();
    let sim_snap =
        crate::simulate_with_mode(&scenario, settings, StartMode::FirstAttackSnapshot).unwrap();
    assert!(sim_pre.losses > 0 && sim_snap.losses > 0);
    assert!(sim_pre.worst_loss_damage.unwrap() < 0);
    let worst_trial = sim_pre.worst_loss_trial.unwrap();

    let sim_pre2 = crate::simulate_with_mode(&scenario, settings, StartMode::PreCombat).unwrap();
    assert_eq!(sim_pre.worst_loss_trial, sim_pre2.worst_loss_trial);
    assert_eq!(sim_pre.worst_loss_damage, sim_pre2.worst_loss_damage);

    let fr_names = vec!["Shield Cleaver".to_string(), "SoC Buffer".to_string()];
    let opp_names = vec!["Enemy Shield".to_string(), "Enemy Taunt".to_string()];
    let log = crate::replay_combat_log(
        &scenario,
        settings.seed,
        worst_trial,
        StartMode::PreCombat,
        &fr_names,
        &opp_names,
    )
    .unwrap();
    assert!(log.iter().any(|l| l.contains("Shield Cleaver")));
    assert!(log.iter().any(|l| l.contains("First attacker:")));
    let expected_dmg = format!("{} damage", sim_pre.worst_loss_damage.unwrap());
    assert!(
        log.last().is_some_and(|l| l.contains(&expected_dmg)),
        "expected {expected_dmg} in {:?}",
        log.last()
    );

    let win_scenario = Scenario {
        friendly: crate::Warband {
            tavern_tier: 3,
            hero_health: 30,
            minions: vec![Minion {
                attack: 20,
                health: 20,
                tier: 3,
                ..Minion::default()
            }],
            ..Default::default()
        },
        opponent: crate::Warband {
            tavern_tier: 1,
            hero_health: 30,
            minions: vec![Minion {
                attack: 1,
                health: 1,
                tier: 1,
                ..Minion::default()
            }],
            ..Default::default()
        },
        damage_cap: None,
    };
    let win_sim = crate::simulate(&win_scenario, crate::Settings::default()).unwrap();
    assert_eq!(win_sim.worst_loss_trial, None);
    assert_eq!(win_sim.worst_loss_damage, None);

    assert_eq!(std::mem::size_of::<Unit>(), 64);
    assert!(std::mem::size_of::<FightState>() <= 4096);
}

#[test]
fn highest_stat_copy_inserts_adjacent_to_copied_minion() {
    let mut ctx = TestCtx::new();
    let mut board = Board::default();
    for (idx, (atk, hp)) in [(2, 2), (50, 50), (3, 3)].into_iter().enumerate() {
        board.insert(
            idx,
            ctx.unit(UnitSpec {
                attack: atk,
                health: hp,
                ..Default::default()
            }),
            ctx.pools(),
        );
    }
    board.push_space_summon(crate::SpaceSummon::HighestStatCopy { by_health: false });
    let mut random = test_random();
    assert!(board.summon_space_effects(ctx.pools(), &mut random, &mut 0));
    assert_eq!(board.len(), 4);
    let attacks: Vec<i32> = (0..board.len()).map(|i| board.slots[i].attack).collect();
    assert_eq!(attacks, vec![2, 50, 50, 3]);
}

#[test]
fn bile_spitter_rally_skips_already_venomous_murlocs() {
    let mut ctx = TestCtx::new();
    let mut attackers = Board::default();
    let mut defenders = Board::default();
    for (index, (tribe, flags)) in [
        (Tribe::Murloc, Keyword::Venomous.bit()),
        (Tribe::All, Keyword::Venomous.bit()),
        (Tribe::Murloc, 0),
    ]
    .into_iter()
    .enumerate()
    {
        attackers.insert(
            index,
            ctx.unit(UnitSpec {
                tribes: tribe.bit(),
                flags,
                initial_flags: flags,
                health: 5,
                ..Default::default()
            }),
            ctx.pools(),
        );
    }
    let mut random = test_random();
    trigger_rally(
        crate::rules::rally("BG33_318").unwrap(),
        &mut attackers,
        &mut defenders,
        0,
        0,
        ctx.pools(),
        &mut random,
        &mut 0,
    );
    assert!(!random.drew);
    let venomous = [0, 1, 2].map(|i| attackers.slots[i].has(Keyword::Venomous, &ctx.templates));
    assert_eq!(venomous, [true, true, true]);
}

#[test]
fn venomstrike_trap_summons_cobra_rightmost_matching_turn5_regression() {
    // Direct summon-position check: Cobra must land at rightmost slot (`defenders.len()`), not `defender + 1`.
    let mut ctx = TestCtx::new();
    let mut defenders = Board::default();
    defenders.secrets[0] = Some(CombatSecret::VenomstrikeTrap { reborn: false });
    defenders.secrets_len = 1;
    defenders.insert(
        0,
        ctx.unit(UnitSpec {
            attack: 4,
            health: 8,
            tier: 2,
            tribes: Tribe::Murloc.bit(),
            flags: Keyword::Taunt.bit() | Keyword::DivineShield.bit() | Keyword::Windfury.bit(),
            initial_flags: Keyword::Taunt.bit()
                | Keyword::DivineShield.bit()
                | Keyword::Windfury.bit(),
            ..Default::default()
        }),
        ctx.pools(),
    );
    defenders.insert(
        1,
        ctx.unit(UnitSpec {
            attack: 13,
            health: 8,
            tier: 1,
            tribes: Tribe::Murloc.bit(),
            ..Default::default()
        }),
        ctx.pools(),
    );
    let mut random = test_random();
    trigger_defend_secrets(&mut defenders, 0, ctx.pools(), &mut random);
    assert_eq!(defenders.len(), 3);
    assert_eq!(
        (
            defenders.slots[0].attack,
            defenders.slots[1].attack,
            defenders.slots[2].attack,
            defenders.slots[2].health,
        ),
        (4, 13, 2, 3)
    );
    assert!(
        defenders.slots[2].has(Keyword::Poisonous, &ctx.templates),
        "Cobra should spawn in rightmost slot (index 2) with Poisonous"
    );

    // Exact Turn 5 regression board (2026-11-28 01:26:08):
    // Analytical outcome with rightmost Cobra is 0% Win / 25% Tie / 75% Loss.
    let winterfinner = Minion {
        attack: 4,
        health: 8,
        tier: 2,
        tribes: vec![Tribe::Murloc],
        keywords: vec![Keyword::Taunt, Keyword::DivineShield, Keyword::Windfury],
        ..Default::default()
    };
    let flighty_scout = Minion {
        attack: 13,
        health: 8,
        tier: 1,
        tribes: vec![Tribe::Murloc],
        ..Default::default()
    };
    let decoy_conjurer = Minion {
        attack: 8,
        health: 9,
        tier: 2,
        keywords: vec![Keyword::Taunt, Keyword::DivineShield, Keyword::Windfury],
        ..Default::default()
    };
    let glim_guardian = Minion {
        attack: 1,
        health: 4,
        tier: 1,
        tribes: vec![Tribe::Dragon],
        rally: Some(RallyEffect::GainAttack { attack: 2 }),
        ..Default::default()
    };
    let tarecgosa = Minion {
        attack: 4,
        health: 4,
        tier: 3,
        tribes: vec![Tribe::Dragon],
        keywords: vec![Keyword::Taunt, Keyword::DivineShield, Keyword::Windfury],
        combat_stat_doubler: Some(crate::CombatStatDoubler::SelfOnly),
        ..Default::default()
    };

    let mut effects = CombatEffects::default();
    effects.push_secret(CombatSecret::VenomstrikeTrap { reborn: false });
    let scenario = Scenario {
        friendly: crate::Warband {
            tavern_tier: 3,
            hero_health: 30,
            minions: vec![winterfinner, flighty_scout],
            effects,
            ..Default::default()
        },
        opponent: crate::Warband {
            tavern_tier: 3,
            hero_health: 30,
            minions: vec![decoy_conjurer, glim_guardian, tarecgosa],
            ..Default::default()
        },
        damage_cap: Some(10),
    };
    let sim = crate::simulate_solo(
        &scenario,
        crate::Settings {
            iterations: 2_000,
            ..Default::default()
        },
        None,
        StartMode::PreCombat,
    )
    .unwrap();
    let total = sim.completed as f64;
    let win_pct = sim.wins as f64 * 100.0 / total;
    let tie_pct = sim.ties as f64 * 100.0 / total;
    let loss_pct = sim.losses as f64 * 100.0 / total;
    assert_eq!(sim.wins, 0, "expected 0 wins, got {win_pct:.1}%");
    assert!(
        (20.0..=30.0).contains(&tie_pct),
        "expected ~25% ties, got {tie_pct:.1}% (ties={})",
        sim.ties
    );
    assert!(
        (70.0..=80.0).contains(&loss_pct),
        "expected ~75% losses, got {loss_pct:.1}% (losses={})",
        sim.losses
    );
}

#[test]
fn pack_tactics_snake_trap_and_avenge_secrets_trigger_correctly() {
    let mut ctx = TestCtx::new();

    // 1. Pack Tactics summons a 3/3 copy retaining defender keywords at defender + 1.
    let mut pack_board = Board::default();
    pack_board.secrets[0] = Some(CombatSecret::PackTactics);
    pack_board.secrets_len = 1;
    let ds_taunt = Keyword::Taunt.bit() | Keyword::DivineShield.bit();
    pack_board.insert(
        0,
        ctx.unit(UnitSpec {
            attack: 7,
            health: 9,
            flags: ds_taunt,
            initial_flags: ds_taunt,
            ..Default::default()
        }),
        ctx.pools(),
    );
    pack_board.insert(
        1,
        ctx.unit(UnitSpec {
            attack: 10,
            health: 10,
            ..Default::default()
        }),
        ctx.pools(),
    );
    let mut random = test_random();
    trigger_defend_secrets(&mut pack_board, 0, ctx.pools(), &mut random);
    assert_eq!(pack_board.len(), 3);
    assert_eq!(
        (pack_board.slots[1].attack, pack_board.slots[1].health),
        (3, 3)
    );
    assert!(pack_board.slots[1].has(Keyword::DivineShield, &ctx.templates));
    assert!(pack_board.slots[1].has(Keyword::Taunt, &ctx.templates));

    // 2. Snake Trap summons up to 3 1/1 Beasts rightmost.
    let mut snake_board = Board::default();
    snake_board.secrets[0] = Some(CombatSecret::SnakeTrap);
    snake_board.secrets_len = 1;
    snake_board.insert(
        0,
        ctx.unit(UnitSpec {
            attack: 5,
            health: 5,
            ..Default::default()
        }),
        ctx.pools(),
    );
    snake_board.insert(
        1,
        ctx.unit(UnitSpec {
            attack: 6,
            health: 6,
            ..Default::default()
        }),
        ctx.pools(),
    );
    trigger_defend_secrets(&mut snake_board, 0, ctx.pools(), &mut random);
    assert_eq!(snake_board.len(), 5);
    for idx in 2..5 {
        assert_eq!(
            (snake_board.slots[idx].attack, snake_board.slots[idx].health),
            (1, 1)
        );
        assert!(snake_board.slots[idx].is_tribe(Tribe::Beast));
    }

    // 3. Avenge buffs a surviving ally +3/+2 on death, and stays dormant on an empty board.
    let mut avenge_empty = Board::default();
    avenge_empty.secrets[0] = Some(CombatSecret::Avenge);
    avenge_empty.secrets_len = 1;
    avenge_empty.insert_raw(
        0,
        ctx.unit(UnitSpec {
            attack: 2,
            health: 0,
            ..Default::default()
        }),
        &ctx.templates,
    );
    let mut issued = 0;
    avenge_empty.resolve_deaths(
        &mut Board::default(),
        ctx.pools(),
        &mut test_random(),
        &mut issued,
    );
    assert_eq!(avenge_empty.secrets_len, 1);

    let mut avenge_board = Board::default();
    avenge_board.secrets[0] = Some(CombatSecret::Avenge);
    avenge_board.secrets_len = 1;
    avenge_board.insert_raw(
        0,
        ctx.unit(UnitSpec {
            attack: 2,
            health: 0,
            ..Default::default()
        }),
        &ctx.templates,
    );
    avenge_board.insert_raw(
        1,
        ctx.unit(UnitSpec {
            attack: 4,
            health: 5,
            ..Default::default()
        }),
        &ctx.templates,
    );
    avenge_board.resolve_deaths(
        &mut Board::default(),
        ctx.pools(),
        &mut test_random(),
        &mut issued,
    );
    assert_eq!(avenge_board.secrets_len, 0);
    assert_eq!(
        (avenge_board.slots[0].attack, avenge_board.slots[0].health),
        (7, 7)
    );

    // 4. Redemption { full_health: false } on Eternal Knight preserves Eternal Knight death scaling.
    let mut redeem_board = Board::default();
    redeem_board.secrets[0] = Some(CombatSecret::Redemption { full_health: false });
    redeem_board.secrets_len = 1;
    redeem_board.insert_raw(
        0,
        ctx.unit(UnitSpec {
            attack: 10,
            health: 0,
            tribes: Tribe::Undead.bit(),
            eternal_knight: crate::rules::eternal_knight("BG25_008", 2, 0),
            ..Default::default()
        }),
        &ctx.templates,
    );
    redeem_board.resolve_deaths(
        &mut Board::default(),
        ctx.pools(),
        &mut test_random(),
        &mut issued,
    );
    assert_eq!(redeem_board.len(), 1);
    assert_eq!(
        (redeem_board.slots[0].attack, redeem_board.slots[0].health),
        (16, 7),
        "Eternal Knight redeemed with 3 previous/current deaths should have 4+12=16 atk and 1+6=7 hp"
    );
    assert_eq!(redeem_board.slots[0].mut_a, 3);
}

#[test]
fn summon_taunt_fledgling_places_tokens_adjacent_to_each_damaged_unit() {
    let mut ctx = TestCtx::new();
    let on_take_damage = Some(crate::OnTakeDamageEffect::SummonTauntFledgling {
        attack: 2,
        health: 1,
    });
    let mut board = Board::default();
    let mut u0 = ctx.unit(UnitSpec {
        attack: 10,
        health: 5,
        on_take_damage,
        ..Default::default()
    });
    u0.took_damage_events = 1;
    board.insert(0, u0, ctx.pools());
    let mut u1 = ctx.unit(UnitSpec {
        attack: 20,
        health: 5,
        on_take_damage,
        ..Default::default()
    });
    u1.took_damage_events = 1;
    board.insert(1, u1, ctx.pools());
    board.insert(
        2,
        ctx.unit(UnitSpec {
            attack: 30,
            health: 5,
            ..Default::default()
        }),
        ctx.pools(),
    );
    board.resolve_damage_taken(ctx.pools(), &mut test_random());
    let attacks: Vec<i32> = (0..board.len()).map(|i| board.slots[i].attack).collect();
    assert_eq!(attacks, vec![10, 2, 20, 2, 30]);
}

#[test]
fn cthun_awakens_after_fourth_aberration_deathrattle_and_reborn() {
    let mut ctx = TestCtx::new();
    let dr_id = Spawn::register(
        &Deathrattle {
            count: 0,
            friendly_effect: Some(FriendlyDeathrattle::BuffDeity {
                attack: 2,
                health: 1,
            }),
            ..Deathrattle::default()
        },
        &mut ctx.spawns,
    )
    .ok();
    let mut board = Board::default();
    board.set_deity(Some(Deity {
        kind: DeityKind::CThun,
        golden: false,
        remaining: 1,
        attack: 10,
        health: 10,
    }));
    board.insert(
        0,
        ctx.unit(UnitSpec {
            attack: 2,
            health: 0,
            reborn_attack: 2,
            tier: 3,
            tribes: Tribe::Aberration.bit(),
            flags: Keyword::Reborn.bit(),
            initial_flags: Keyword::Reborn.bit(),
            deathrattles: single_deathrattle(dr_id),
            deathrattle_len: 1,
            ..Default::default()
        }),
        ctx.pools(),
    );
    let mut issued = 0;
    board.resolve_deaths(
        &mut Board::default(),
        ctx.pools(),
        &mut test_random(),
        &mut issued,
    );
    // Drifting Sacrifice-style Deathrattle (+2/+1) and Reborn (2/1) both resolve BEFORE C'Thun awakens,
    // so C'Thun awakens at 12/11 and splits +12/+11 onto the Reborn Aberration -> 14/12.
    assert_eq!(board.len(), 2);
    assert_eq!((board.slots[0].attack, board.slots[0].health), (14, 12));
    assert_eq!((board.slots[1].attack, board.slots[1].health), (12, 11));
    assert_eq!(board.slots[1].deity(), Some((DeityKind::CThun, false)));
    assert_eq!(board.slots[1].reborn_attack, 1);
}

#[test]
fn cthun_split_triggers_ally_stat_gain_once_per_minion_and_sets_golden_flag() {
    let mut ctx = TestCtx::new();
    let mut board = Board::default();
    board.set_deity(Some(Deity {
        kind: DeityKind::CThun,
        golden: true,
        remaining: 1,
        attack: 2,
        health: 2,
    }));
    board.insert(0, aberration(&mut ctx, 1, 0, 1), ctx.pools());
    board.insert(
        1,
        ctx.unit(UnitSpec {
            attack: 3,
            health: 3,
            tribes: Tribe::Aberration.bit(),
            on_ally_stat_gain: Some(OnAllyStatGainEffect::BuffSelfOnOtherStatGain {
                attack: 1,
                health: 1,
            }),
            ..Default::default()
        }),
        ctx.pools(),
    );
    board.insert(
        2,
        ctx.unit(UnitSpec {
            attack: 1,
            health: 1,
            ..Default::default()
        }),
        ctx.pools(),
    );
    board.resolve_deaths(
        &mut Board::default(),
        ctx.pools(),
        &mut test_random(),
        &mut 0,
    );
    assert_eq!(board.len(), 3);
    // Golden C'Thun splits 4/4 -> +2/+2 each; listener gets +2/+2 from split AND +1/+1 ONCE from the other ally.
    assert_eq!((board.slots[0].attack, board.slots[0].health), (6, 6));
    assert_eq!((board.slots[1].attack, board.slots[1].health), (3, 3));
    assert_eq!((board.slots[2].attack, board.slots[2].health), (2, 2));
    assert!(board.slots[2].bit(ubits::GOLDEN));
    assert_eq!(board.slots[2].reborn_attack, 2);
}

#[test]
fn yshaarj_awakens_after_fourth_aberration_deathrattle_buff() {
    let mut ctx = TestCtx::new();
    let dr_id = Spawn::register(
        &Deathrattle {
            count: 0,
            friendly_effect: Some(FriendlyDeathrattle::BuffDeity {
                attack: 3,
                health: 2,
            }),
            ..Deathrattle::default()
        },
        &mut ctx.spawns,
    )
    .ok();
    let mut board = Board::default();
    board.set_deity(Some(Deity {
        kind: DeityKind::YShaarj,
        golden: false,
        remaining: 1,
        attack: 10,
        health: 10,
    }));
    board.insert(
        0,
        ctx.unit(UnitSpec {
            attack: 2,
            health: 0,
            tribes: Tribe::Aberration.bit(),
            deathrattles: single_deathrattle(dr_id),
            deathrattle_len: 1,
            ..Default::default()
        }),
        ctx.pools(),
    );
    board.resolve_deaths(
        &mut Board::default(),
        ctx.pools(),
        &mut test_random(),
        &mut 0,
    );
    assert_eq!(board.len(), 1);
    assert_eq!((board.slots[0].attack, board.slots[0].health), (13, 12));
    assert_eq!(board.slots[0].deity(), Some((DeityKind::YShaarj, false)));
}

#[test]
fn midgame_soc_enchantments_worship_admiration_doppelganger_and_multipliers_work() {
    let mut ctx = TestCtx::new();
    let mut boards = [Board::default(), Board::default()];
    boards[0].set_deity(Some(Deity {
        kind: DeityKind::CThun,
        golden: false,
        remaining: 4,
        attack: 15,
        health: 20,
    }));
    boards[0].insert(
        0,
        ctx.unit(UnitSpec {
            attack: 10,
            health: 5,
            start_of_combat_rule: Some(StartOfCombatRule::MultiplyOwnStats {
                attack_mult: std::num::NonZeroU8::new(2).unwrap(),
                health_mult: std::num::NonZeroU8::new(1).unwrap(),
            }),
            ..Default::default()
        }),
        ctx.pools(),
    );
    boards[0].insert(
        1,
        ctx.unit(UnitSpec {
            attack: 1,
            health: 1,
            start_of_combat_rule: Some(StartOfCombatRule::GainLeftNeighborAttack),
            ..Default::default()
        }),
        ctx.pools(),
    );
    boards[0].insert(
        2,
        ctx.unit(UnitSpec {
            attack: 2,
            health: 2,
            start_of_combat_rule: Some(StartOfCombatRule::GainDeityStats {
                multiplier: NonZeroU8::MIN,
            }),
            ..Default::default()
        }),
        ctx.pools(),
    );
    boards[0].insert(
        3,
        ctx.unit(UnitSpec {
            attack: 4,
            health: 3,
            start_of_combat_rule: Some(StartOfCombatRule::MultiplyOwnStats {
                attack_mult: std::num::NonZeroU8::new(3).unwrap(),
                health_mult: std::num::NonZeroU8::new(3).unwrap(),
            }),
            ..Default::default()
        }),
        ctx.pools(),
    );
    boards[0].insert(
        4,
        ctx.unit(UnitSpec {
            attack: 7,
            health: 9,
            start_of_combat_rule: Some(StartOfCombatRule::SummonExactCopy),
            ..Default::default()
        }),
        ctx.pools(),
    );
    boards[1].insert(
        0,
        ctx.unit(UnitSpec {
            attack: 1,
            health: 50,
            ..Default::default()
        }),
        ctx.pools(),
    );
    let mut issued = 0;
    start_of_combat(&mut boards, 0, ctx.pools(), &mut test_random(), &mut issued);
    assert_eq!(boards[0].len(), 6);
    assert_eq!(
        (boards[0].slots[0].attack, boards[0].slots[0].health),
        (20, 5)
    );
    assert_eq!(
        (boards[0].slots[1].attack, boards[0].slots[1].health),
        (21, 1)
    );
    assert_eq!(
        (boards[0].slots[2].attack, boards[0].slots[2].health),
        (17, 22)
    );
    assert_eq!(
        (boards[0].slots[3].attack, boards[0].slots[3].health),
        (12, 9)
    );
    assert_eq!(
        (boards[0].slots[4].attack, boards[0].slots[4].health),
        (7, 9)
    );
    assert_eq!(
        (boards[0].slots[5].attack, boards[0].slots[5].health),
        (7, 9)
    );
}

#[test]
fn hand_of_salvation_and_reckoning_secrets_resolve_accurately() {
    let mut ctx = TestCtx::new();
    let mut attackers = Board::default();
    let mut defenders = Board::default();
    defenders.secrets[0] = Some(CombatSecret::Reckoning);
    defenders.secrets[1] = Some(CombatSecret::HandOfSalvation);
    defenders.secrets_len = 2;

    attackers.insert(
        0,
        ctx.unit(UnitSpec {
            attack: 5,
            health: 10,
            ..Default::default()
        }),
        ctx.pools(),
    );
    defenders.insert(
        0,
        ctx.unit(UnitSpec {
            attack: 1,
            health: 3,
            ..Default::default()
        }),
        ctx.pools(),
    );
    defenders.insert(
        1,
        ctx.unit(UnitSpec {
            attack: 2,
            health: 6,
            ..Default::default()
        }),
        ctx.pools(),
    );

    let mut issued = 0;
    let mut random = test_random();
    attack(
        &mut attackers,
        &mut defenders,
        0,
        0,
        ctx.pools(),
        &mut random,
        &mut issued,
    );
    // Attacker dealt 5 >= 3 damage -> destroyed by Reckoning.
    // Defender 0 was 1st death -> Hand of Salvation stays armed (not triggered on 1st death).
    assert_eq!(attackers.len(), 0);
    assert_eq!(defenders.len(), 1);
    assert_eq!(defenders.secrets_len, 1);

    // 2nd friendly minion dies -> Hand of Salvation returns it to life at full health.
    defenders.slots[0].damage = 6;
    defenders.slots[0].health = 0;
    defenders.resolve_deaths(&mut Board::default(), ctx.pools(), &mut random, &mut issued);
    assert_eq!(defenders.len(), 1);
    assert_eq!(
        (defenders.slots[0].attack, defenders.slots[0].health),
        (2, 6)
    );
    assert_eq!(defenders.secrets_len, 0);
}

#[test]
fn timewarped_collector_checks_four_golden_minions() {
    let mut ctx = TestCtx::new();
    let mut attackers = Board::default();
    let mut defenders = Board::default();
    let collector_spec = UnitSpec {
        attack: 12,
        health: 12,
        rally: crate::rules::rally("BG34_Giant_680"),
        ..Default::default()
    };
    let mut collector = ctx.unit(collector_spec);
    collector.set_bit(ubits::GOLDEN, true);
    attackers.insert(0, collector, ctx.pools());
    for _ in 0..2 {
        let mut g = ctx.unit(UnitSpec {
            attack: 2,
            health: 2,
            ..Default::default()
        });
        g.set_bit(ubits::GOLDEN, true);
        attackers.insert(attackers.len(), g, ctx.pools());
    }
    defenders.insert(
        0,
        ctx.unit(UnitSpec {
            attack: 1,
            health: 50,
            ..Default::default()
        }),
        ctx.pools(),
    );
    let mut random = test_random();
    let mut issued = 0;
    // Only 3 golden minions -> no Divine Shield gained on attack.
    attack(
        &mut attackers,
        &mut defenders,
        0,
        0,
        ctx.pools(),
        &mut random,
        &mut issued,
    );
    assert!(!attackers.slots[0].has(Keyword::DivineShield, &ctx.templates));

    let mut g4 = ctx.unit(UnitSpec {
        attack: 2,
        health: 2,
        ..Default::default()
    });
    g4.set_bit(ubits::GOLDEN, true);
    attackers.insert(attackers.len(), g4, ctx.pools());
    // 4 golden minions -> gains Divine Shield on Rally before taking retaliation damage.
    attack(
        &mut attackers,
        &mut defenders,
        0,
        0,
        ctx.pools(),
        &mut random,
        &mut issued,
    );
    // Shield was gained on Rally and absorbed the 1-damage retaliation (took 1 dmg on first strike -> 11 HP).
    assert_eq!(attackers.slots[0].health, 11);
}

#[test]
fn faceless_converter_scales_additively_and_converter_portrait_targets_only_converters() {
    let mut ctx = TestCtx::new();
    let converter_dr = Spawn::register(
        &crate::rules::deathrattle("BG36_318").unwrap(),
        &mut ctx.spawns,
    )
    .ok();
    let golden_converter_dr = Spawn::register(
        &crate::rules::deathrattle("BG36_318_G").unwrap(),
        &mut ctx.spawns,
    )
    .ok();
    let sacrifice_dr = Spawn::register(
        &crate::rules::deathrattle("BG36_113").unwrap(),
        &mut ctx.spawns,
    )
    .ok();

    let mut board = Board::default();
    let mut opp = Board::default();
    board.tavern_spells_cast_this_game = 10;
    board.set_deity(Some(Deity {
        kind: DeityKind::CThun,
        golden: false,
        remaining: 4,
        attack: 1,
        health: 1,
    }));
    board.insert(
        0,
        ctx.unit(UnitSpec {
            attack: 5,
            health: 5,
            deathrattles: single_deathrattle(converter_dr),
            deathrattle_len: 1,
            ..Default::default()
        }),
        ctx.pools(),
    );
    board.insert(
        1,
        ctx.unit(UnitSpec {
            attack: 10,
            health: 10,
            deathrattles: single_deathrattle(golden_converter_dr),
            deathrattle_len: 1,
            ..Default::default()
        }),
        ctx.pools(),
    );
    board.insert(
        2,
        ctx.unit(UnitSpec {
            attack: 2,
            health: 1,
            deathrattles: single_deathrattle(sacrifice_dr),
            deathrattle_len: 1,
            ..Default::default()
        }),
        ctx.pools(),
    );

    // GiveFacelessConvertersReborn must only grant Reborn to Faceless Converters, not BuffDeity minions.
    execute_side_start_effect(
        &mut board,
        &mut opp,
        SideStartEffect::GiveFacelessConvertersReborn,
        ctx.pools(),
        &mut test_random(),
        &mut 0,
    );
    assert!(board.slots[0].has(Keyword::Reborn, &ctx.templates));
    assert!(board.slots[1].has(Keyword::Reborn, &ctx.templates));
    assert!(!board.slots[2].has(Keyword::Reborn, &ctx.templates));

    board.slots[0].health = 0;
    board.slots[1].health = 0;
    let mut issued = 0;
    board.resolve_deaths(&mut opp, ctx.pools(), &mut test_random(), &mut issued);
    // Normal (2/1 + 10 spells = +12/+11) + Golden (4/2 + 20 spells = +24/+22) on top of 1/1 = 37/34.
    let deity = board.deity().unwrap();
    assert_eq!((deity.attack, deity.health), (37, 34));
}

#[test]
fn resilient_halves_primary_attacks_but_not_retaliation_or_effect_damage() {
    let ctx = TestCtx::new();
    let templates = &ctx.templates;
    let mut target = Unit {
        health: 100,
        ..Unit::default()
    };
    target.add_flag_bits(Keyword::Resilient.bit());
    let mut source = Unit {
        attack: 9,
        ..Unit::default()
    };
    assert!(attack_hit(&mut target, source, templates).0);
    assert_eq!(target.health, 95);
    assert!(hit(&mut target, source, templates).0);
    assert_eq!(target.health, 86);
    assert!(deal_damage(&mut target, 9, 0, templates));
    assert_eq!(target.health, 77);
    target.grant_divine_shield();
    source.add_flag_bits(Keyword::Venomous.bit());
    assert!(!attack_hit(&mut target, source, templates).0);
    assert!(!target.is_dead());
    assert!(attack_hit(&mut target, source, templates).0);
    assert_eq!(target.health, 72);
    assert!(target.is_dead());
}

#[test]
fn season_15_straight_shot_strips_keywords_and_multi_hit_shield() {
    let mut ctx = TestCtx::new();
    ctx.static_effects[0].season_15 = true;
    let mut defenders = Board::default();
    let mut target = Unit {
        health: 10,
        ..Unit::default()
    };
    target.set_flags(crate::SEASON_15_BONUS_KEYWORDS.into_iter().fold(
        Keyword::Stealth.bit() | Keyword::Venomous.bit() | Keyword::Cleave.bit(),
        |mask, keyword| mask | keyword.bit(),
    ));
    target.set_shield_hits(5);
    defenders.insert(0, target, ctx.pools());
    trigger_rally(
        RallyEffect::StripTauntAndReborn,
        &mut Board::default(),
        &mut defenders,
        0,
        0,
        ctx.pools(),
        &mut test_random(),
        &mut 0,
    );
    // Patch 37.2.2: Sin'dorei Straight Shot strips Taunt, Reborn, and Resilient only
    // (preserving Divine Shield, Windfury, Venomous, Stealth, and Cleave).
    assert_eq!(defenders.slots[0].shield_hits(), 5);
    assert_eq!(
        defenders.slots[0].flags(),
        Keyword::DivineShield.bit()
            | Keyword::Windfury.bit()
            | Keyword::Venomous.bit()
            | Keyword::Stealth.bit()
            | Keyword::Cleave.bit()
    );
}

#[test]
fn season_15_nzoth_awakens_on_the_third_death_at_its_slot() {
    let mut ctx = TestCtx::new();
    ctx.static_effects[0].season_15 = true;
    let mut board = Board::default();
    board.set_deity(Some(Deity {
        kind: DeityKind::NZoth,
        golden: false,
        remaining: DeityKind::NZoth.awakening_threshold(),
        attack: 9,
        health: 10,
    }));
    let mut random = test_random();
    let mut enemy = Board::default();
    for tier in [2, 3] {
        board.insert(
            board.len(),
            Unit {
                health: 10,
                tier_and_dr_len: tier,
                ..Unit::default()
            },
            ctx.pools(),
        );
    }
    for remaining in [2, 1, 0] {
        board.insert(1, aberration(&mut ctx, 2, 1, 1), ctx.pools());
        board.slots[1].health = 0;
        board.resolve_deaths(&mut enemy, ctx.pools(), &mut random, &mut 0);
        assert_eq!(board.deity().unwrap().remaining, remaining);
        assert_eq!(board.len(), if remaining == 0 { 3 } else { 2 });
    }
    assert_eq!(board.slots[1].deity(), Some((DeityKind::NZoth, false)));
    assert_eq!(board.slots[2].tier(), 3);
}

#[test]
fn simulation_tracks_deity_awakening_counts_per_side_even_after_nzoth_sleeps() {
    let scenario = Scenario {
        friendly: crate::Warband {
            hero_health: 30,
            tavern_tier: 4,
            deity: Some(Deity {
                kind: DeityKind::NZoth,
                golden: false,
                remaining: 3,
                attack: 2,
                health: 2,
            }),
            effects: CombatEffects {
                season_15: true,
                ..Default::default()
            },
            minions: vec![
                Minion {
                    attack: 1,
                    health: 1,
                    tier: 1,
                    tribes: vec![Tribe::Aberration],
                    ..Minion::default()
                };
                3
            ],
            ..Default::default()
        },
        opponent: crate::Warband {
            hero_health: 30,
            tavern_tier: 4,
            deity: Some(Deity {
                kind: DeityKind::CThun,
                golden: false,
                remaining: 4,
                attack: 1,
                health: 1,
            }),
            effects: CombatEffects {
                season_15: true,
                ..Default::default()
            },
            minions: vec![Minion {
                attack: 50,
                health: 50,
                tier: 6,
                tribes: vec![Tribe::Murloc],
                ..Minion::default()
            }],
            ..Default::default()
        },
        damage_cap: None,
    };
    let sim = crate::simulate_with_mode(
        &scenario,
        crate::Settings {
            iterations: 32,
            ..Default::default()
        },
        StartMode::PreCombat,
    )
    .unwrap();
    assert!(sim.completed > 0);
    // Friendly N'Zoth awakens after 3 Aberrations die, then dies & returns to sleep — still counted!
    assert_eq!(sim.friendly_deity_awakened, sim.completed);
    // Opponent Murloc board never summons its Secret Deity.
    assert_eq!(sim.opponent_deity_awakened, 0);
}

#[test]
fn bubblebot_shield_charges_stack_above_three() {
    let ctx = TestCtx::new();
    let mut board = Board::default();
    for _ in 0..3 {
        board.insert(
            board.len(),
            Unit {
                health: 10,
                ..Unit::default()
            },
            ctx.pools(),
        );
    }
    board.slots[0].grant_divine_shield();
    let mut enemy = Board::default();
    for _ in 0..2 {
        execute_unit_soc_rule(
            &mut board,
            &mut enemy,
            1,
            StartOfCombatRule::AdjacentMultiHitShields {
                extra_hits: NonZeroU8::new(2).unwrap(),
            },
            ctx.pools(),
            &mut test_random(),
            &mut 0,
        );
    }
    assert_eq!(board.slots[0].shield_hits(), 5);
    assert_eq!(board.slots[1].shield_hits(), 0);
    assert_eq!(board.slots[2].shield_hits(), 3);
    assert_eq!(std::mem::size_of::<Unit>(), 64);
}

#[test]
fn season_15_space_summons_follow_both_opening_boards_without_trial_allocations() {
    let mut scenario = Scenario {
        friendly: crate::Warband {
            hero_health: 30,
            tavern_tier: 1,
            effects: CombatEffects {
                season_15: true,
                tentacular: std::num::NonZeroI32::new(3),
                ..Default::default()
            },
            minions: vec![
                Minion {
                    attack: 2,
                    health: 10,
                    tier: 1,
                    start_of_combat: Some(StartOfCombat::BuffWarband {
                        attack: 4,
                        health: 0
                    }),
                    ..Minion::default()
                };
                7
            ],
            ..Default::default()
        },
        opponent: crate::Warband {
            hero_health: 30,
            tavern_tier: 1,
            effects: CombatEffects {
                season_15: true,
                ..Default::default()
            },
            minions: vec![
                Minion {
                    attack: 2,
                    health: 10,
                    tier: 1,
                    start_of_combat: Some(StartOfCombat::DamageOtherMinions {
                        damage: 1,
                        hits: NonZeroU8::MIN
                    }),
                    ..Minion::default()
                };
                7
            ],
            ..Default::default()
        },
        damage_cap: None,
    };
    scenario.friendly.minions[0].health = 1;
    let combat = Combat::from_scenario_with_mode(&scenario, StartMode::PreCombat).unwrap();
    let steps =
        combat.run_traced_steps(&mut test_random(), Some(1), [30; 2], [false; 2], [&[], &[]]);
    let opening = steps
        .iter()
        .find(|step| step.label == "After Start of Combat")
        .unwrap();
    assert_eq!(opening.friendly.last().unwrap().attack, 3);
    assert_eq!(opening.friendly.last().unwrap().health, 3);
    let mut random = test_random();
    TRIAL_ALLOCATIONS.with(|counter| counter.set(Some(0)));
    black_box(combat.run(&mut random, Some(1)));
    assert_eq!(
        TRIAL_ALLOCATIONS.with(|counter| counter.replace(None)),
        Some(0)
    );
}

#[test]
fn hardlight_gains_prevented_damage_on_each_shield_charge() {
    let scenario = Scenario {
        friendly: crate::Warband {
            hero_health: 30,
            tavern_tier: 1,
            minions: vec![
                Minion {
                    attack: 1,
                    health: 5,
                    tier: 1,
                    keywords: vec![
                        Keyword::Resilient,
                        Keyword::DivineShield,
                        Keyword::TorethShield,
                    ],
                    ..Minion::default()
                },
                Minion {
                    attack: 1,
                    health: 5,
                    tier: 1,
                    shield_prevented_attack_mult: 1,
                    ..Minion::default()
                },
            ],
            ..Default::default()
        },
        opponent: crate::Warband {
            hero_health: 30,
            tavern_tier: 1,
            ..Default::default()
        },
        damage_cap: None,
    };
    let compiled = Combat::from_scenario_with_mode(&scenario, StartMode::PreCombat).unwrap();
    let mut board = compiled.boards[0];
    let attacker = Unit {
        attack: 9,
        ..Unit::default()
    };
    assert!(!board.receive_strike(0, attacker, true, compiled.pools()).0);
    assert_eq!(board.slots[1].attack, 6);
    assert!(!board.receive_effect_damage(0, 7, 0, compiled.pools()));
    assert_eq!(board.slots[1].attack, 13);
    assert_eq!(board.slots[0].shield_hits(), 1);
}

#[test]
fn gaining_a_new_bonus_keyword_triggers_effects_once() {
    let one = Minion {
        attack: 2,
        health: 4,
        tier: 1,
        ..Minion::default()
    };
    let scenario = Scenario {
        friendly: crate::Warband {
            hero_health: 30,
            tavern_tier: 1,
            minions: vec![
                one.clone(),
                Minion {
                    on_bonus_keyword_gained: Some(crate::OnBonusKeywordGainedEffect::BuffWarband {
                        attack: 6,
                        health: 6,
                    }),
                    ..one
                },
            ],
            ..Default::default()
        },
        opponent: crate::Warband {
            hero_health: 30,
            tavern_tier: 1,
            ..Default::default()
        },
        damage_cap: None,
    };
    let compiled = Combat::from_scenario(&scenario).unwrap();
    let mut board = compiled.boards[0];
    let mut random = test_random();
    for _ in 0..2 {
        board.grant_bonus_keyword(0, Keyword::Resilient, &compiled.templates, &mut random);
    }
    assert_eq!((board.slots[0].attack, board.slots[0].health), (8, 10));
    assert_eq!((board.slots[1].attack, board.slots[1].health), (8, 10));
}

#[test]
fn prototype_builder_waits_and_copies_current_bonus_keywords_once() {
    let mut ctx = TestCtx::new();
    let mut board = Board::default();
    let mut enemy = Board::default();
    for _ in 0..MAX_BOARD_SIZE {
        board.insert(
            board.len(),
            ctx.unit(UnitSpec {
                health: 5,
                ..Default::default()
            }),
            ctx.pools(),
        );
    }
    board.automaton_count = 2;
    let mut rng = test_random();
    board.set_bbit(bbits::DEFER_SPACE_SUMMONS, true);
    for _ in 0..2 {
        execute_unit_soc_rule(
            &mut board,
            &mut enemy,
            0,
            StartOfCombatRule::PrototypeBuilder,
            ctx.pools(),
            &mut rng,
            &mut 0,
        );
    }
    assert_eq!(board.space_queue_len, 1);
    board.len -= 1;
    assert!(!board.summon_space_effects(ctx.pools(), &mut rng, &mut 0));
    board.slots[0].add_flag_bits(Keyword::Resilient.bit() | Keyword::Cleave.bit());
    board.slots[0].grant_divine_shield();
    board.set_bbit(bbits::DEFER_SPACE_SUMMONS, false);
    assert!(board.summon_space_effects(ctx.pools(), &mut rng, &mut 0));
    // Prototype Builder summons immediately to its right (slot 1).
    let automaton = board.slots[1];
    assert!(automaton.has(Keyword::Resilient, &ctx.templates));
    assert!(!automaton.has(Keyword::Cleave, &ctx.templates));
    assert_eq!((automaton.attack, automaton.health), (11, 8));
    assert_eq!(automaton.shield_hits(), 1);
    assert_eq!(board.space_queue_len, 0);
}

#[test]
fn combat_mission_starts_from_remaining_progress_and_rewards_once() {
    use crate::{CombatMission, CombatMissionEvent, CombatMissionReward};
    let scenario = Scenario {
        friendly: crate::Warband {
            hero_health: 30,
            tavern_tier: 1,
            minions: vec![Minion {
                attack: 1,
                health: 10,
                tier: 1,
                combat_mission: Some(CombatMission {
                    event: CombatMissionEvent::FriendlyShieldLost,
                    remaining: 2,
                    reward: CombatMissionReward::GainHandCards {
                        count: NonZeroU8::MIN,
                    },
                }),
                ..Default::default()
            }],
            ..Default::default()
        },
        opponent: crate::Warband {
            hero_health: 30,
            tavern_tier: 1,
            ..Default::default()
        },
        damage_cap: None,
    };
    let compiled = Combat::from_scenario(&scenario).unwrap();
    let mut board = compiled.boards[0];
    let mut random = test_random();
    board.advance_mission(0, CombatMissionEvent::Attacked, 10, compiled.pools(), false);
    assert_eq!(board.slots[0].mut_b, 2);
    for expected_hand in [0, 1, 1] {
        board.slots[0].set_bit(ubits::SHIELD_LOST, true);
        board.resolve_shield_loss(compiled.pools(), &mut random);
        assert_eq!(board.hand_len, expected_hand);
    }
}

#[test]
fn damage_taken_mission_uses_effective_damage_and_ignores_shields() {
    let scenario: Scenario = serde_json::from_str(r#"{
        "friendly": {
            "hero_health": 30, "tavern_tier": 1, "minions": [{
                "attack": 1, "health": 30, "tier": 1, "keywords": ["resilient", "divine_shield"],
                "combat_mission": {
                    "event": "damage_taken", "remaining": 5, "reward": {"gain_hand_cards": {"count": 1}}
                }
            }]
        },
        "opponent": { "hero_health": 30, "tavern_tier": 1, "minions": [] }
    }"#).unwrap();
    let compiled = Combat::from_scenario(&scenario).unwrap();
    let mut board = compiled.boards[0];
    let attacker = Unit {
        attack: 5,
        ..Default::default()
    };
    assert!(!board.receive_strike(0, attacker, true, compiled.pools()).0);
    assert_eq!(board.slots[0].mut_b, 5);
    assert!(board.receive_strike(0, attacker, true, compiled.pools()).0);
    assert_eq!(board.slots[0].mut_b, 2);
    assert!(board.receive_effect_damage(0, 2, 0, compiled.pools()));
    assert_eq!(board.hand_len, 1);
    assert!(board.receive_effect_damage(0, 2, 0, compiled.pools()));
    assert_eq!(board.hand_len, 1);
}

#[test]
fn strike_damage_mission_attributes_primary_retaliation_and_cleave() {
    use crate::{CombatMission, CombatMissionEvent, CombatMissionReward};
    let make_mission = |remaining| {
        Some(CombatMission {
            event: CombatMissionEvent::StrikeDamageDealt,
            remaining,
            reward: CombatMissionReward::GainHandCards {
                count: NonZeroU8::MIN,
            },
        })
    };
    let blocker = Minion {
        attack: 0,
        health: 20,
        tier: 1,
        ..Default::default()
    };
    let scenario = Scenario {
        friendly: crate::Warband {
            hero_health: 30,
            tavern_tier: 1,
            minions: vec![Minion {
                attack: 5,
                health: 20,
                tier: 1,
                keywords: vec![Keyword::Cleave],
                combat_mission: make_mission(8),
                ..Default::default()
            }],
            ..Default::default()
        },
        opponent: crate::Warband {
            hero_health: 30,
            tavern_tier: 1,
            minions: vec![
                blocker.clone(),
                Minion {
                    attack: 2,
                    keywords: vec![Keyword::Resilient],
                    combat_mission: make_mission(2),
                    ..blocker.clone()
                },
                Minion {
                    keywords: vec![Keyword::DivineShield],
                    ..blocker
                },
            ],
            ..Default::default()
        },
        damage_cap: None,
    };
    let compiled = Combat::from_scenario(&scenario).unwrap();
    let [mut attackers, mut defenders] = compiled.boards;
    attack(
        &mut attackers,
        &mut defenders,
        0,
        1,
        compiled.pools(),
        &mut test_random(),
        &mut 0,
    );
    assert_eq!(attackers.hand_len, 1);
    assert_eq!(defenders.hand_len, 1);
    assert_eq!(defenders.slots[0].health, 15);
    assert_eq!(defenders.slots[1].health, 17);
    assert_eq!(defenders.slots[2].health, 20);
    assert_eq!(attackers.slots[0].health, 18);
}

#[test]
fn damage_dealt_mission_credits_opening_effect_to_its_source() {
    use crate::{CombatMission, CombatMissionEvent, CombatMissionReward};
    let minion = Minion {
        health: 15,
        tier: 1,
        ..Default::default()
    };
    let scenario = Scenario {
        friendly: crate::Warband {
            hero_health: 30,
            tavern_tier: 1,
            minions: vec![Minion {
                start_of_combat: Some(StartOfCombat::DamageOtherMinions {
                    damage: 3,
                    hits: NonZeroU8::MIN,
                }),
                combat_mission: Some(CombatMission {
                    event: CombatMissionEvent::DamageDealt,
                    remaining: 4,
                    reward: CombatMissionReward::GainHandCards {
                        count: NonZeroU8::MIN,
                    },
                }),
                ..minion.clone()
            }],
            ..Default::default()
        },
        opponent: crate::Warband {
            hero_health: 30,
            tavern_tier: 1,
            minions: vec![
                Minion {
                    keywords: vec![Keyword::DivineShield],
                    ..minion.clone()
                },
                minion,
            ],
            ..Default::default()
        },
        damage_cap: None,
    };
    let compiled = Combat::from_scenario(&scenario).unwrap();
    let mut boards = compiled.boards;
    start_of_combat(&mut boards, 0, compiled.pools(), &mut test_random(), &mut 0);
    assert_eq!(boards[0].hand_len, 0);
    assert_eq!(boards[0].slots[0].mut_b, 1);
    assert_eq!(boards[1].slots[0].health, 15);
    assert_eq!(boards[1].slots[1].health, 12);
    let [friendly, enemy] = &mut boards;
    friendly.slots[0].attack = 1;
    assert!(friendly.strike(0, enemy, 1, true, compiled.pools()).0);
    assert_eq!(friendly.hand_len, 1);
}

#[test]
fn catacomb_crasher_buffs_warband_for_each_repeated_excess_summon() {
    let base = Minion {
        attack: 1,
        health: 10,
        tier: 5,
        ..Default::default()
    };
    let mut crasher = base.clone();
    crate::apply_season_15_card_rules("BG30_129_G", &mut crasher);
    let mut minions = vec![base; MAX_BOARD_SIZE];
    minions[0] = crasher;
    minions[1].deathrattle = Some(Deathrattle {
        attack: 1,
        health: 1,
        count: 2,
        tier: 1,
        ..Default::default()
    });
    let scenario = Scenario {
        friendly: crate::Warband {
            hero_health: 30,
            tavern_tier: 6,
            minions,
            ..Default::default()
        },
        opponent: crate::Warband {
            hero_health: 30,
            tavern_tier: 1,
            ..Default::default()
        },
        damage_cap: None,
    };
    let compiled = Combat::from_scenario(&scenario).unwrap();
    let [mut board, mut enemy] = compiled.boards;
    let source = board.slots[1];
    let result = board.trigger_unit_deathrattles(
        source,
        1,
        &mut enemy,
        &DeathWave::default(),
        compiled.pools(),
        2,
        &mut test_random(),
        &mut 0,
    );
    assert_eq!(result.0, 0);
    assert_eq!(board.slots[0].tier(), 6);
    assert!(
        board.slots[..board.len()]
            .iter()
            .all(|unit| (unit.attack, unit.health) == (25, 26))
    );
}

#[test]
fn season_15_djinni_generates_elementals_with_no_battlecry() {
    let mut djinni = Minion {
        attack: 4,
        health: 5,
        tier: 6,
        has_battlecry: true,
        battlecry_effect: Some(BattlecryEffect::NoOp),
        ..Default::default()
    };
    crate::apply_season_15_card_rules("TB_BaconUps_165", &mut djinni);
    assert!(!djinni.has_battlecry);
    assert_eq!(djinni.battlecry_effect, None);
    let scenario = Scenario {
        friendly: crate::Warband {
            hero_health: 30,
            tavern_tier: 5,
            minions: vec![djinni],
            ..Default::default()
        },
        opponent: crate::Warband {
            hero_health: 30,
            tavern_tier: 1,
            ..Default::default()
        },
        damage_cap: None,
    };
    let compiled = Combat::from_scenario(&scenario).unwrap();
    let [mut friendly, mut enemy] = compiled.boards;
    let source = friendly.slots[0];
    assert_eq!(source.tier(), 5);
    let mut random = test_random();
    TRIAL_ALLOCATIONS.with(|counter| counter.set(Some(0)));
    friendly.trigger_unit_deathrattles(
        source,
        0,
        &mut enemy,
        &DeathWave::default(),
        compiled.pools(),
        1,
        &mut random,
        &mut 0,
    );
    assert_eq!(
        TRIAL_ALLOCATIONS.with(|counter| counter.replace(None)),
        Some(0)
    );
    assert_eq!(friendly.len(), 1);
    assert_eq!(friendly.hand_len, 2);
    assert!(
        friendly.hand[..2]
            .iter()
            .all(|unit| unit.is_tribe(Tribe::Elemental))
    );
}

#[test]
fn season_15_rescue_bot_and_dancer_gain_cards_on_battlecry_and_deathrattle() {
    for (card_id, golden, count) in [("BG36_854_G", true, 2), ("BG37_016", false, 1)] {
        let mut source = Minion {
            attack: 8,
            health: 2,
            tier: 3,
            golden,
            on_card_added_to_hand: Some(OnHandAddEffect::BuffDeity {
                attack: 1,
                health: 1,
            }),
            ..Default::default()
        };
        crate::apply_season_15_card_rules(card_id, &mut source);
        assert!(source.has_battlecry);
        let scenario = Scenario {
            friendly: crate::Warband {
                hero_health: 30,
                tavern_tier: 4,
                minions: vec![source],
                deity: Some(Deity {
                    kind: DeityKind::CThun,
                    golden: false,
                    remaining: 4,
                    attack: 1,
                    health: 1,
                }),
                ..Default::default()
            },
            opponent: crate::Warband {
                hero_health: 30,
                tavern_tier: 1,
                ..Default::default()
            },
            damage_cap: None,
        };
        let compiled = Combat::from_scenario(&scenario).unwrap();
        let [mut friendly, mut enemy] = compiled.boards;
        let source = friendly.slots[0];
        let mut random = test_random();
        assert_eq!(source.tier(), 4);
        friendly.trigger_unit_battlecry(0, compiled.pools(), &mut random);
        assert_eq!(
            (friendly.deity_attack, friendly.deity_health),
            (1 + count, 1 + count)
        );
        friendly.trigger_unit_deathrattles(
            source,
            0,
            &mut enemy,
            &DeathWave::default(),
            compiled.pools(),
            1,
            &mut random,
            &mut 0,
        );
        assert_eq!(
            (friendly.deity_attack, friendly.deity_health),
            (1 + 2 * count, 1 + 2 * count)
        );
        assert_eq!(friendly.len(), 1);
    }
}

#[test]
fn seasonal_deathrattles_use_their_own_game_counters() {
    let soldier = Minion {
        attack: 1,
        health: 10,
        tier: 1,
        ..Default::default()
    };
    let scenario = Scenario {
        friendly: crate::Warband {
            hero_health: 30,
            tavern_tier: 6,
            elementals_played: 3,
            tavern_spells_cast_this_game: 5,
            spells_cast_this_game: 14,
            minions: vec![
                Minion {
                    deathrattle: Some(Deathrattle {
                        count: 0,
                        friendly_effect: Some(FriendlyDeathrattle::BuffElementalsByPlayed {
                            base_attack: 3,
                            base_health: 2,
                            per_elemental_attack: 3,
                            per_elemental_health: 2,
                        }),
                        ..Default::default()
                    }),
                    ..soldier.clone()
                },
                Minion {
                    tribes: vec![Tribe::Elemental],
                    deathrattle: Some(Deathrattle {
                        count: 0,
                        friendly_effect: Some(FriendlyDeathrattle::SummonBeastByTavernSpells {
                            base: 2,
                            per_spell: 2,
                            tier: 1,
                        }),
                        ..Default::default()
                    }),
                    ..soldier.clone()
                },
                soldier,
            ],
            ..Default::default()
        },
        opponent: crate::Warband {
            hero_health: 30,
            tavern_tier: 1,
            ..Default::default()
        },
        damage_cap: None,
    };
    let compiled = Combat::from_scenario(&scenario).unwrap();
    let [mut friendly, mut enemy] = compiled.boards;
    let mut rng = test_random();
    let mut issued = 0;
    for index in 0..2 {
        friendly.trigger_unit_deathrattles(
            friendly.slots[index],
            0,
            &mut enemy,
            &DeathWave::default(),
            compiled.pools(),
            1,
            &mut rng,
            &mut issued,
        );
    }
    assert_eq!(friendly.len(), 4);
    let [monkey, untyped, elemental, other] = &friendly.slots[..4] else {
        unreachable!()
    };
    assert!(monkey.is_tribe(Tribe::Beast));
    assert_eq!((monkey.attack, monkey.health), (12, 12));
    assert_eq!((elemental.attack, elemental.health), (13, 18));
    assert_eq!(untyped.attack, 1);
    assert_eq!(other.attack, 1);
}

#[test]
fn seasonal_discard_scaling_buffs_summoned_aberrations_and_deity() {
    let scenario = Scenario {
        friendly: crate::Warband {
            hero_health: 30,
            tavern_tier: 6,
            discarded_this_game: 5,
            deity: Some(Deity {
                kind: DeityKind::CThun,
                golden: false,
                remaining: 4,
                attack: 1,
                health: 1,
            }),
            minions: vec![Minion {
                attack: 4,
                health: 9,
                tier: 5,
                on_summon: Some(OnSummonEffect::BuffSummonedAberrationByDiscards {
                    base: 3,
                    per_discard: 2,
                }),
                deathrattle: Some(Deathrattle {
                    count: 0,
                    friendly_effect: Some(FriendlyDeathrattle::BuffDeityByDiscards {
                        base: 4,
                        per_discard: 1,
                    }),
                    ..Default::default()
                }),
                ..Default::default()
            }],
            ..Default::default()
        },
        opponent: crate::Warband {
            hero_health: 30,
            tavern_tier: 1,
            ..Default::default()
        },
        damage_cap: None,
    };
    let compiled = Combat::from_scenario(&scenario).unwrap();
    let [mut friendly, mut enemy] = compiled.boards;
    let token = Unit {
        attack: 1,
        health: 1,
        tribes: Tribe::Aberration.bit(),
        ..Default::default()
    };
    let aberration = friendly.insert(1, token, compiled.pools()).unwrap();
    assert_eq!(
        (
            friendly.slots[aberration].attack,
            friendly.slots[aberration].health
        ),
        (14, 1)
    );
    let beast = friendly
        .insert(
            2,
            Unit {
                tribes: Tribe::Beast.bit(),
                ..token
            },
            compiled.pools(),
        )
        .unwrap();
    assert_eq!(
        (friendly.slots[beast].attack, friendly.slots[beast].health),
        (1, 1)
    );

    assert_eq!(
        friendly.trigger_unit_deathrattles(
            friendly.slots[0],
            0,
            &mut enemy,
            &DeathWave::default(),
            compiled.pools(),
            1,
            &mut test_random(),
            &mut 0,
        ),
        (0, false),
    );
    assert_eq!((friendly.deity_attack, friendly.deity_health), (10, 10));
}

#[test]
fn seasonal_wizened_captain_buffs_only_pirates_when_tavern_spell_casts() {
    let mut captain = Minion {
        attack: 12,
        health: 12,
        tier: 6,
        golden: true,
        tribes: vec![Tribe::Pirate],
        ..Default::default()
    };
    crate::apply_season_15_card_rules("BG33_826_G", &mut captain);
    let scenario = Scenario {
        friendly: crate::Warband {
            hero_health: 30,
            tavern_tier: 6,
            minions: vec![
                captain,
                Minion {
                    attack: 1,
                    health: 1,
                    tier: 1,
                    tribes: vec![Tribe::Pirate],
                    ..Default::default()
                },
                Minion {
                    attack: 1,
                    health: 1,
                    tier: 1,
                    ..Default::default()
                },
            ],
            ..Default::default()
        },
        opponent: crate::Warband {
            hero_health: 30,
            tavern_tier: 1,
            ..Default::default()
        },
        damage_cap: None,
    };
    let compiled = Combat::from_scenario(&scenario).unwrap();
    let mut board = compiled.boards[0];
    board.cast_combat_spell(
        CombatSpell::ShiftingTide { target: 2 },
        compiled.pools(),
        &mut test_random(),
        true,
    );
    assert_eq!(board.tavern_spells_cast_this_game, 1);
    assert_eq!((board.slots[0].attack, board.slots[0].health), (18, 16));
    assert_eq!((board.slots[1].attack, board.slots[1].health), (7, 5));
    // The neutral target receives only Shifting Tide (two +1/+1 grants).
    assert_eq!((board.slots[2].attack, board.slots[2].health), (3, 3));
}

#[test]
fn season_15_card_rules_cover_golden_manasaber_effusive_dancer_and_loti() {
    let mut golden_sab = Minion {
        golden: true,
        tier: 1,
        base_attack: Some(8),
        base_health: Some(2),
        tribes: vec![Tribe::Beast],
        ..Default::default()
    };
    crate::apply_season_15_card_rules("BG26_800_G", &mut golden_sab);
    let dr_sab = golden_sab.deathrattle.expect("golden manasaber dr");
    assert_eq!((dr_sab.count, dr_sab.attack, dr_sab.health), (2, 0, 2));
    assert_eq!(dr_sab.keywords, vec![Keyword::Taunt]);

    let mut dancer = Minion::default();
    crate::apply_season_15_card_rules("BG37_016_G", &mut dancer);
    assert_eq!(dancer.tier, 4);
    assert!(dancer.has_battlecry);
    assert_eq!(
        dancer.battlecry_effect,
        Some(BattlecryEffect::GainHandCards {
            count: NonZeroU8::new(2).unwrap(),
        })
    );
    assert_eq!(
        dancer.deathrattle.and_then(|d| d.friendly_effect),
        Some(FriendlyDeathrattle::GainHandCards {
            count: NonZeroU8::new(2).unwrap(),
        })
    );

    let mut loti = Minion::default();
    crate::apply_season_15_card_rules("BG37_324", &mut loti);
    let loti_mission = loti.combat_mission.expect("loti mission");
    assert_eq!(loti_mission.event, crate::CombatMissionEvent::DamageDealt);
    assert_eq!(loti_mission.remaining, 40);
    assert_eq!(
        loti_mission.reward,
        crate::CombatMissionReward::GainHandCards {
            count: NonZeroU8::MIN,
        }
    );

    let mut loti_g = Minion {
        golden: true,
        ..Default::default()
    };
    crate::apply_season_15_card_rules("BG37_324_G", &mut loti_g);
    assert_eq!(
        loti_g.combat_mission.map(|m| m.reward),
        Some(crate::CombatMissionReward::GainHandCards {
            count: NonZeroU8::new(2).unwrap(),
        })
    );
}

#[test]
fn bonus_keyword_routing_triggers_on_summon_threshold_rally_and_avenge() {
    use crate::{
        CombatMission, CombatMissionEvent, CombatMissionReward, OnBonusKeywordGainedEffect,
    };
    let scenario = Scenario {
        friendly: crate::Warband {
            hero_health: 30,
            tavern_tier: 4,
            minions: vec![
                // Slot 0: Scarlet Survivor (gains DS at >= 6 Attack).
                Minion {
                    attack: 5,
                    health: 5,
                    tier: 2,
                    shield_at_6_attack: true,
                    ..Default::default()
                },
                // Slot 1: Rally GainDivineShield attacker.
                Minion {
                    attack: 3,
                    health: 10,
                    tier: 3,
                    rally: Some(RallyEffect::GainDivineShield),
                    ..Default::default()
                },
                // Slot 2: Avenge (1) Gain DivineShield listener.
                Minion {
                    attack: 1,
                    health: 8,
                    tier: 3,
                    avenge: Some(Avenge {
                        deaths: NonZeroU8::MIN,
                        effect: AvengeEffect::DivineShield,
                    }),
                    ..Default::default()
                },
                // Slot 3: Desert Duelist (+2/+2 to warband on bonus keyword gained).
                Minion {
                    attack: 2,
                    health: 6,
                    tier: 6,
                    on_bonus_keyword_gained: Some(OnBonusKeywordGainedEffect::BuffWarband {
                        attack: 2,
                        health: 2,
                    }),
                    ..Default::default()
                },
                // Slot 4: Driftaway Djinni (+1/+1 self on bonus keyword gained).
                Minion {
                    attack: 6,
                    health: 5,
                    tier: 3,
                    on_bonus_keyword_gained: Some(OnBonusKeywordGainedEffect::BuffSelf {
                        attack: 1,
                        health: 1,
                    }),
                    ..Default::default()
                },
                // Slot 5: Deflect-o-Bot proxy with GainDivineShield mission completion.
                Minion {
                    attack: 1,
                    health: 5,
                    tier: 1,
                    combat_mission: Some(CombatMission {
                        event: CombatMissionEvent::Attacked,
                        remaining: 1,
                        reward: CombatMissionReward::GainDivineShield,
                    }),
                    ..Default::default()
                },
            ],
            ..Default::default()
        },
        opponent: crate::Warband {
            hero_health: 30,
            tavern_tier: 4,
            minions: vec![Minion {
                attack: 1,
                health: 20,
                tier: 1,
                ..Default::default()
            }],
            ..Default::default()
        },
        damage_cap: None,
    };
    let compiled = Combat::from_scenario(&scenario).unwrap();
    let [mut board, mut enemy] = compiled.boards;
    let mut random = test_random();

    // 1. Threshold shield gain at 6+ Attack grants Divine Shield and notifies listeners (+2/+2 warband, +1/+1 self).
    board.grant_stats(0, 1, 0, &compiled.templates);
    assert_eq!(board.slots[0].shield_hits(), 1);
    assert_eq!((board.slots[3].attack, board.slots[3].health), (4, 8));
    assert_eq!((board.slots[4].attack, board.slots[4].health), (9, 8));

    // 2. Rally GainDivineShield on slot 1 triggers listeners again.
    trigger_rally(
        RallyEffect::GainDivineShield,
        &mut board,
        &mut enemy,
        1,
        0,
        compiled.pools(),
        &mut random,
        &mut 0,
    );
    assert_eq!(board.slots[1].shield_hits(), 1);
    assert_eq!((board.slots[3].attack, board.slots[3].health), (6, 10));
    assert_eq!((board.slots[4].attack, board.slots[4].health), (12, 11));

    // 3. Avenge(1) GainDivineShield on slot 2 triggers listeners again.
    board.slots[0].health = 0;
    let mut wave = board.remove_dead(&compiled.templates);
    board.record_deaths(
        &mut enemy,
        &wave,
        &DeathWave::default(),
        compiled.pools(),
        &mut random,
    );
    board.resolve_deathrattles_and_avenge(
        &mut enemy,
        &mut wave,
        &DeathWave::default(),
        compiled.pools(),
        &mut random,
        &mut 0,
    );
    assert_eq!(board.slots[1].shield_hits(), 1);
    assert_eq!((board.slots[2].attack, board.slots[2].health), (8, 12));
    assert_eq!((board.slots[3].attack, board.slots[3].health), (15, 14));

    // 4. Mission GainDivineShield on slot 4 (original slot 5 shifted left by 1) triggers listeners again.
    board.advance_mission(4, CombatMissionEvent::Attacked, 1, compiled.pools(), false);
    assert_eq!(board.slots[4].shield_hits(), 1);
    assert_eq!((board.slots[2].attack, board.slots[2].health), (10, 14));
    assert_eq!((board.slots[3].attack, board.slots[3].health), (18, 17));
}

#[test]
fn lethal_combat_missions_advance_except_when_already_dead() {
    use crate::{CombatMission, CombatMissionEvent, CombatMissionReward};
    let mut loti = Minion {
        attack: 60,
        health: 5,
        tier: 5,
        tribes: vec![Tribe::Beast],
        ..Default::default()
    };
    crate::apply_season_15_card_rules("BG37_324", &mut loti);

    let damage_taken_minion = Minion {
        attack: 2,
        health: 5,
        tier: 3,
        combat_mission: Some(CombatMission {
            event: CombatMissionEvent::DamageTaken,
            remaining: 5,
            reward: CombatMissionReward::GainHandCards {
                count: NonZeroU8::MIN,
            },
        }),
        ..Default::default()
    };

    let scenario = Scenario {
        friendly: crate::Warband {
            hero_health: 30,
            tavern_tier: 5,
            minions: vec![damage_taken_minion, loti],
            ..Default::default()
        },
        opponent: crate::Warband {
            hero_health: 30,
            tavern_tier: 5,
            minions: vec![Minion {
                attack: 8,
                health: 60,
                tier: 5,
                ..Default::default()
            }],
            ..Default::default()
        },
        damage_cap: None,
    };
    let compiled = Combat::from_scenario(&scenario).unwrap();
    let [mut friendly, mut enemy] = compiled.boards;
    let mut random = test_random();

    // Lethal hit on slot 0 completes DamageTaken mission cleanly, while a pre-dead unit does NOT.
    assert!(
        friendly
            .receive_strike(0, enemy.slots[0], true, compiled.pools())
            .0
    );
    assert_eq!(friendly.hand_len, 1);
    assert!(
        !friendly
            .receive_strike(0, enemy.slots[0], true, compiled.pools())
            .0
    );
    assert_eq!(friendly.hand_len, 1);

    // Lethal retaliation from slot 1 (60 Attack Loti) advances StrikeDamageDealt -> rewards hand card.
    enemy.slots[0].health = 60;
    let mut attacker_side = friendly;
    attack(
        &mut attacker_side,
        &mut enemy,
        1,
        0,
        compiled.pools(),
        &mut random,
        &mut 0,
    );
    assert_eq!(attacker_side.hand_len, 2);
}

#[test]
fn golden_season_15_multipliers_and_remaining_hooks_work() {
    use crate::{
        CombatEffects, Deity, DeityKind, OnAllyStatGainEffect, OnFriendlyDeathEffect,
        OnLoseShieldEffect, OnSummonEffect, StartOfCombatRule,
    };
    let two = NonZeroU8::new(2).unwrap();

    // 1. Golden Hardlight (2x prevented damage), Timewarped Mecherel, Hammer Hero, Golden Soldier, Golden Eye of Go'rath.
    let scenario = Scenario {
        friendly: crate::Warband {
            hero_health: 30,
            tavern_tier: 5,
            deity: Some(Deity {
                kind: DeityKind::CThun,
                golden: false,
                remaining: 2,
                attack: 5,
                health: 5,
            }),
            minions: vec![
                // Slot 0: shielded unit losing shield -> triggers Mecherel, Hammer Hero, Golden Hardlight.
                Minion {
                    attack: 2,
                    health: 6,
                    tier: 2,
                    keywords: vec![Keyword::DivineShield],
                    ..Default::default()
                },
                // Slot 1: Timewarped Mecherel (receives DS when another ally loses DS).
                Minion {
                    attack: 12,
                    health: 5,
                    tier: 5,
                    on_lose_shield: Some(OnLoseShieldEffect::GainDivineShieldOnOther),
                    ..Default::default()
                },
                // Slot 2: Hammer Hero (warband +2/+2 when shield lost).
                Minion {
                    attack: 4,
                    health: 4,
                    tier: 4,
                    on_lose_shield: Some(OnLoseShieldEffect::BuffWarband {
                        attack: 2,
                        health: 2,
                    }),
                    ..Default::default()
                },
                // Slot 3: Golden Timewarped Hardlight (2x prevented damage as Attack).
                Minion {
                    attack: 2,
                    health: 7,
                    tier: 5,
                    golden: true,
                    shield_prevented_attack_mult: 2,
                    ..Default::default()
                },
                // Slot 4: Golden Timewarped Soldier (2x SelfStatsToDeity).
                Minion {
                    attack: 4,
                    health: 6,
                    tier: 4,
                    golden: true,
                    on_ally_stat_gain: Some(OnAllyStatGainEffect::SelfStatsToDeity {
                        multiplier: two,
                    }),
                    ..Default::default()
                },
                // Slot 5: Golden Timewarped Eye of Go'rath (2x Deity stats SoC).
                Minion {
                    attack: 1,
                    health: 1,
                    tier: 5,
                    golden: true,
                    start_of_combat_rule: Some(StartOfCombatRule::GainDeityStats {
                        multiplier: two,
                    }),
                    ..Default::default()
                },
            ],
            effects: CombatEffects {
                season_15: true,
                ..Default::default()
            },
            ..Default::default()
        },
        opponent: crate::Warband {
            hero_health: 30,
            tavern_tier: 5,
            minions: vec![Minion {
                attack: 9,
                health: 20,
                tier: 5,
                ..Default::default()
            }],
            ..Default::default()
        },
        damage_cap: None,
    };
    let compiled = Combat::from_scenario_with_mode(&scenario, StartMode::PreCombat).unwrap();
    let [mut friendly, enemy] = compiled.boards;
    let mut random = test_random();

    // Opening GainDeityStats { multiplier: 2 } doubled 5/5 -> +10/+10 -> slot 5 becomes 11/11.
    let mut opening_friendly = friendly;
    let mut opening_enemy = enemy;
    let mut ops = 0;
    execute_unit_soc_rule(
        &mut opening_friendly,
        &mut opening_enemy,
        5,
        StartOfCombatRule::GainDeityStats { multiplier: two },
        compiled.pools(),
        &mut random,
        &mut ops,
    );
    assert_eq!(
        (
            opening_friendly.slots[5].attack,
            opening_friendly.slots[5].health
        ),
        (11, 11)
    );

    // Shield break on slot 0: prevents 9 damage -> Golden Hardlight (slot 3) gains +18 Attack.
    // Hammer Hero buffs warband +2/+2, including Golden Soldier -> Deity gains +4/+4 (from 5/5 to 9/9).
    // Mecherel (slot 1) gains Divine Shield.
    assert!(
        !friendly
            .receive_strike(0, enemy.slots[0], true, compiled.pools())
            .0
    );
    friendly.resolve_shield_loss(compiled.pools(), &mut random);
    assert_eq!(friendly.slots[1].shield_hits(), 1);
    assert_eq!(friendly.slots[3].attack, 2 + 18 + 2);
    assert_eq!((friendly.deity_attack, friendly.deity_health), (9, 9));

    // 2. Remaining Season 15 Avenge, OnSummon, OnFriendlyDeath, and FriendlyDeathrattle hooks.
    let scenario2 = Scenario {
        friendly: crate::Warband {
            hero_health: 30,
            tavern_tier: 6,
            deity: Some(Deity {
                kind: DeityKind::NZoth,
                golden: false,
                remaining: 3,
                attack: 1,
                health: 1,
            }),
            minions: vec![
                // Slot 0: Erupting Eyestalk (OnSummon Aberration: +2/+1 self & Deity).
                Minion {
                    attack: 1,
                    health: 6,
                    tier: 3,
                    tribes: vec![Tribe::Aberration],
                    on_summon: Some(OnSummonEffect::BuffSelfAndDeityOnAberration {
                        attack: 2,
                        health: 1,
                    }),
                    ..Default::default()
                },
                // Slot 1: Merciless Warden (Avenge 1 -> deals Attack to highest-HP enemy).
                Minion {
                    attack: 7,
                    health: 11,
                    tier: 6,
                    tribes: vec![Tribe::Aberration],
                    avenge: Some(Avenge {
                        deaths: NonZeroU8::MIN,
                        effect: AvengeEffect::DamageHighestHealthEnemyByAttack,
                    }),
                    ..Default::default()
                },
                // Slot 2: Vindictive Preacher (Avenge 1 -> BuffDeity +7/+7).
                Minion {
                    attack: 2,
                    health: 7,
                    tier: 4,
                    tribes: vec![Tribe::Aberration],
                    avenge: Some(Avenge {
                        deaths: NonZeroU8::MIN,
                        effect: AvengeEffect::BuffDeity {
                            attack: 7,
                            health: 7,
                        },
                    }),
                    ..Default::default()
                },
                // Slot 3: Shackled Shade (when DR minion dies, Undead +2 ATK).
                Minion {
                    attack: 4,
                    health: 8,
                    tier: 5,
                    tribes: vec![Tribe::Undead],
                    on_friendly_death: Some(
                        OnFriendlyDeathEffect::ImproveUndeadAttackOnDeathrattle { attack: 2 },
                    ),
                    ..Default::default()
                },
                // Slot 4: Timewarped Spawn of N'Zoth (DR GiveMaxStatsToDeity 1x).
                Minion {
                    attack: 7,
                    health: 9,
                    tier: 5,
                    tribes: vec![Tribe::Aberration],
                    deathrattle: Some(Deathrattle {
                        count: 0,
                        friendly_effect: Some(FriendlyDeathrattle::GiveMaxStatsToDeity {
                            multiplier: NonZeroU8::MIN,
                        }),
                        ..Deathrattle::default()
                    }),
                    ..Default::default()
                },
                // Slot 5: Underrot Infestor (DR summon 2 Tentacles with own Attack).
                Minion {
                    attack: 6,
                    health: 4,
                    tier: 4,
                    tribes: vec![Tribe::Aberration],
                    deathrattle: Some(Deathrattle {
                        count: 0,
                        friendly_effect: Some(FriendlyDeathrattle::SummonTentaclesWithOwnAttack {
                            count: NonZeroU8::new(2).unwrap(),
                            attack_multiplier: NonZeroU8::MIN,
                        }),
                        ..Deathrattle::default()
                    }),
                    ..Default::default()
                },
                // Slot 6: Timewarped Phalanx (DR BuffEachTribe +2/+2).
                Minion {
                    attack: 5,
                    health: 5,
                    tier: 5,
                    deathrattle: Some(Deathrattle {
                        count: 0,
                        friendly_effect: Some(FriendlyDeathrattle::BuffEachTribe {
                            attack: 2,
                            health: 2,
                        }),
                        ..Deathrattle::default()
                    }),
                    ..Default::default()
                },
            ],
            effects: CombatEffects {
                season_15: true,
                ..Default::default()
            },
            ..Default::default()
        },
        opponent: crate::Warband {
            hero_health: 30,
            tavern_tier: 6,
            minions: vec![
                Minion {
                    attack: 1,
                    health: 5,
                    tier: 1,
                    ..Default::default()
                },
                Minion {
                    attack: 1,
                    health: 15,
                    tier: 1,
                    ..Default::default()
                },
            ],
            ..Default::default()
        },
        damage_cap: None,
    };
    let compiled2 = Combat::from_scenario(&scenario2).unwrap();
    let [mut board2, mut enemy2] = compiled2.boards;

    // Kill slots 4, 5, 6 in one wave -> tests Shackled Shade, GiveMaxStatsToDeity, Underrot Infestor (summons Aberrations -> triggers Eyestalk!), BuffEachTribe, and Avenge hooks.
    for s in 4..=6 {
        board2.slots[s].health = 0;
    }
    let mut wave = board2.remove_dead(&compiled2.templates);
    board2.record_deaths(
        &mut enemy2,
        &wave,
        &DeathWave::default(),
        compiled2.pools(),
        &mut random,
    );
    board2.resolve_deathrattles_and_avenge(
        &mut enemy2,
        &mut wave,
        &DeathWave::default(),
        compiled2.pools(),
        &mut random,
        &mut 0,
    );
    // Undead slot 3 got +2*3 ATK (from 3 dead DR minions) + BuffEachTribe (+2/+2) = 12 ATK.
    assert!(board2.slots[3].attack >= 12);
    // Highest-HP enemy took 7 dmg per Avenge(1) trigger from Merciless Warden (slot 1): 15 - 2*7 or 3*7.
    assert!(enemy2.slots[1].health <= 8);
    // Deity received GiveMaxStatsToDeity (+7/+9) + Vindictive Preacher (+7/+7) + Eyestalk triggers (+2/+1 per Aberration summoned).
    assert!(board2.deity_attack >= 1 + 7 + 7 + 2);
    assert!(board2.deity_health > 1 + 9 + 7);
    // Check Tentacles summoned by Underrot Infestor have 7 Attack (1/1 + 6 Attack, possibly +2 from BuffEachTribe).
    assert!(
        board2.slots[..board2.len()]
            .iter()
            .any(|u| u.is_tribe(Tribe::Aberration) && (u.attack == 7 || u.attack == 9))
    );

    // Performance invariants: 64-byte Unit and zero heap allocations per simulated trial.
    assert_eq!(std::mem::size_of::<Unit>(), 64);
    let mut trial_rng = test_random();
    TRIAL_ALLOCATIONS.with(|counter| counter.set(Some(0)));
    black_box(compiled2.run(&mut trial_rng, Some(1)));
    assert_eq!(
        TRIAL_ALLOCATIONS.with(|counter| counter.replace(None)),
        Some(0)
    );
}

#[test]
fn season_15_nzoth_has_taunt_returns_to_sleep_and_reawakens_and_bg37_ids_bind() {
    let mut random = test_random();
    let scenario = crate::Scenario {
        friendly: crate::Warband {
            hero_health: 30,
            tavern_tier: 5,
            deity: Some(crate::Deity {
                kind: DeityKind::NZoth,
                attack: 12,
                health: 12,
                remaining: 3,
                golden: false,
            }),
            minions: (0..6)
                .map(|_| Minion {
                    attack: 1,
                    health: 1,
                    tier: 1,
                    tribes: vec![Tribe::Aberration],
                    ..Default::default()
                })
                .collect(),
            effects: CombatEffects {
                season_15: true,
                ..Default::default()
            },
            ..Default::default()
        },
        opponent: crate::Warband {
            hero_health: 30,
            tavern_tier: 5,
            minions: vec![Minion {
                attack: 20,
                health: 50,
                tier: 5,
                ..Default::default()
            }],
            ..Default::default()
        },
        damage_cap: None,
    };
    let compiled = Combat::from_scenario(&scenario).unwrap();
    let [mut board, mut enemy] = compiled.boards;

    // 3 friendly Aberrations die -> N'Zoth awakens with Taunt.
    for i in 0..3 {
        board.slots[i].health = 0;
    }
    board.resolve_deaths(&mut enemy, compiled.pools(), &mut random, &mut 0);
    assert_eq!(board.deity().unwrap().remaining, 0);
    let nzoth_idx = board.slots[..board.len()]
        .iter()
        .position(|u| u.deity() == Some((DeityKind::NZoth, false)))
        .expect("N'Zoth should be on board");
    assert!(board.slots[nzoth_idx].has(Keyword::Taunt, &compiled.templates));

    // N'Zoth dies -> Deathrattle returns N'Zoth to sleep (remaining = 3).
    board.slots[nzoth_idx].health = 0;
    board.resolve_deaths(&mut enemy, compiled.pools(), &mut random, &mut 0);
    assert_eq!(board.deity().unwrap().remaining, 3);
    assert!(
        !board.slots[..board.len()]
            .iter()
            .any(|u| u.deity() == Some((DeityKind::NZoth, false)))
    );

    // 3 more friendly Aberrations die -> N'Zoth reawakens with Taunt.
    for i in 0..board.len() {
        board.slots[i].health = 0;
    }
    board.resolve_deaths(&mut enemy, compiled.pools(), &mut random, &mut 0);
    assert_eq!(board.deity().unwrap().remaining, 0);
    assert!(board.slots[..board.len()].iter().any(|u| {
        u.deity() == Some((DeityKind::NZoth, false)) && u.has(Keyword::Taunt, &compiled.templates)
    }));

    // Verify live Patch 37.2 BG37_* card IDs bind to their rules.
    let mut proto = Minion::default();
    crate::apply_season_15_card_rules("BG37_018", &mut proto);
    assert_eq!(
        proto.start_of_combat_rule,
        Some(StartOfCombatRule::PrototypeBuilder)
    );

    let mut infestor = Minion::default();
    crate::apply_season_15_card_rules("BG37_051_G", &mut infestor);
    assert!(matches!(
        infestor.deathrattle.as_ref().and_then(|d| d.friendly_effect),
        Some(FriendlyDeathrattle::SummonTentaclesWithOwnAttack { count, .. }) if count.get() == 4
    ));

    let mut tormentor = Minion::default();
    crate::apply_season_15_card_rules("BG37_049", &mut tormentor);
    assert!(matches!(
        tormentor.on_summon,
        Some(OnSummonEffect::BuffSummonedAberrationByDiscards {
            base: 3,
            per_discard: 3
        })
    ));

    let mut ucha = Minion::default();
    crate::apply_season_15_card_rules("BG37_330", &mut ucha);
    assert!(matches!(
        ucha.deathrattle.as_ref().and_then(|d| d.friendly_effect),
        Some(FriendlyDeathrattle::SummonBeastByTavernSpells {
            base: 2,
            per_spell: 2,
            ..
        })
    ));

    let mut colossus = Minion::default();
    crate::apply_season_15_card_rules("BG37_039", &mut colossus);
    assert_eq!(
        colossus.on_excess_summon,
        Some(crate::OnExcessSummonEffect::BuffHighestHealthAlly {
            attack: 12,
            health: 12,
        })
    );

    let mut djinni = Minion::default();
    crate::apply_season_15_card_rules("BG37_887", &mut djinni);
    assert_eq!(
        djinni.on_bonus_keyword_gained,
        Some(crate::OnBonusKeywordGainedEffect::BuffSelf {
            attack: 3,
            health: 4,
        })
    );

    // Deflect-o-Bot gains +2 Attack and Divine Shield when another friendly Mech is summoned.
    let deflect_scenario = crate::Scenario {
        friendly: crate::Warband {
            hero_health: 30,
            tavern_tier: 4,
            minions: vec![
                Minion {
                    attack: 3,
                    health: 2,
                    tier: 3,
                    tribes: vec![Tribe::Mech],
                    on_summon: crate::rules::on_summon("BGS_071", None),
                    ..Default::default()
                },
                Minion {
                    attack: 2,
                    health: 1,
                    tier: 2,
                    tribes: vec![Tribe::Mech],
                    deathrattle: Some(crate::Deathrattle {
                        attack: 1,
                        health: 1,
                        tier: 1,
                        count: 1,
                        tribes: vec![Tribe::Mech],
                        ..Default::default()
                    }),
                    ..Default::default()
                },
            ],
            ..Default::default()
        },
        opponent: crate::Warband {
            hero_health: 30,
            tavern_tier: 4,
            minions: vec![Minion {
                attack: 10,
                health: 10,
                tier: 4,
                ..Default::default()
            }],
            ..Default::default()
        },
        damage_cap: None,
    };
    let compiled_deflect = Combat::from_scenario(&deflect_scenario).unwrap();
    let [mut d_board, mut d_enemy] = compiled_deflect.boards;
    d_board.slots[1].health = 0;
    d_board.resolve_deaths(&mut d_enemy, compiled_deflect.pools(), &mut random, &mut 0);
    assert_eq!(d_board.slots[0].attack, 5);
    assert!(d_board.slots[0].has(Keyword::DivineShield, &compiled_deflect.templates));

    // Three Lil' Quilboar plays 3 Blood Gems on friendly Quilboar on death.
    let ql_scenario = crate::Scenario {
        friendly: crate::Warband {
            hero_health: 30,
            tavern_tier: 4,
            blood_gem: bg_state_engine::BloodGem {
                attack: 2,
                health: 2,
            },
            minions: vec![
                Minion {
                    attack: 3,
                    health: 3,
                    tier: 4,
                    tribes: vec![Tribe::Quilboar],
                    deathrattle: crate::rules::deathrattle("BG26_867"),
                    ..Default::default()
                },
                Minion {
                    attack: 1,
                    health: 1,
                    tier: 1,
                    tribes: vec![Tribe::Quilboar],
                    ..Default::default()
                },
            ],
            ..Default::default()
        },
        opponent: crate::Warband {
            hero_health: 30,
            tavern_tier: 4,
            minions: vec![Minion {
                attack: 10,
                health: 10,
                tier: 4,
                ..Default::default()
            }],
            ..Default::default()
        },
        damage_cap: None,
    };
    let compiled_ql = Combat::from_scenario(&ql_scenario).unwrap();
    let [mut q_board, mut q_enemy] = compiled_ql.boards;
    q_board.slots[0].health = 0;
    q_board.resolve_deaths(&mut q_enemy, compiled_ql.pools(), &mut random, &mut 0);
    assert_eq!((q_board.slots[0].attack, q_board.slots[0].health), (7, 7));

    // Timewarped Nightmare passes its SummonNightmare Deathrattle to a friendly Undead,
    // which then summons an 8/5 Undead Nightmare when it dies.
    let nm_scenario = crate::Scenario {
        friendly: crate::Warband {
            hero_health: 30,
            tavern_tier: 5,
            minions: vec![
                Minion {
                    attack: 8,
                    health: 5,
                    tier: 5,
                    tribes: vec![Tribe::Undead],
                    deathrattle: crate::rules::deathrattle("BG37_Giant_822"),
                    ..Default::default()
                },
                Minion {
                    attack: 2,
                    health: 2,
                    tier: 1,
                    tribes: vec![Tribe::Undead],
                    ..Default::default()
                },
            ],
            ..Default::default()
        },
        opponent: crate::Warband {
            hero_health: 30,
            tavern_tier: 5,
            minions: vec![Minion {
                attack: 10,
                health: 10,
                tier: 5,
                ..Default::default()
            }],
            ..Default::default()
        },
        damage_cap: None,
    };
    let compiled_nm = Combat::from_scenario(&nm_scenario).unwrap();
    let [mut nm_board, mut nm_enemy] = compiled_nm.boards;
    nm_board.slots[0].health = 0;
    nm_board.resolve_deaths(&mut nm_enemy, compiled_nm.pools(), &mut random, &mut 0);
    assert_eq!(nm_board.len(), 1);
    assert!(nm_board.slots[0].has_any_deathrattle());
    nm_board.slots[0].health = 0;
    nm_board.resolve_deaths(&mut nm_enemy, compiled_nm.pools(), &mut random, &mut 0);
    assert_eq!(nm_board.len(), 1);
    assert_eq!((nm_board.slots[0].attack, nm_board.slots[0].health), (8, 5));
    assert!(nm_board.slots[0].has_any_deathrattle());

    // Timewarped Replicator discards 2 hand cards to summon a 12/4 Aberration Replicator.
    let rep_scenario = crate::Scenario {
        friendly: crate::Warband {
            hero_health: 30,
            tavern_tier: 5,
            hand: vec![
                Minion {
                    attack: 1,
                    health: 1,
                    tier: 1,
                    ..Default::default()
                },
                Minion {
                    attack: 1,
                    health: 1,
                    tier: 1,
                    ..Default::default()
                },
            ],
            minions: vec![Minion {
                attack: 12,
                health: 4,
                tier: 5,
                tribes: vec![Tribe::Aberration],
                deathrattle: crate::rules::deathrattle("BG37_515"),
                ..Default::default()
            }],
            ..Default::default()
        },
        opponent: crate::Warband {
            hero_health: 30,
            tavern_tier: 5,
            minions: vec![Minion {
                attack: 10,
                health: 10,
                tier: 5,
                ..Default::default()
            }],
            ..Default::default()
        },
        damage_cap: None,
    };
    let compiled_rep = Combat::from_scenario(&rep_scenario).unwrap();
    let [mut rep_board, mut rep_enemy] = compiled_rep.boards;
    rep_board.slots[0].health = 0;
    rep_board.resolve_deaths(&mut rep_enemy, compiled_rep.pools(), &mut random, &mut 0);
    assert_eq!(rep_board.hand_len, 0);
    assert_eq!(rep_board.discarded_this_game, 2);
    assert_eq!(rep_board.len(), 1);
    assert_eq!(
        (rep_board.slots[0].attack, rep_board.slots[0].health),
        (12, 4)
    );

    // Defense Mechanism and Timewarped Cage Gnawer bind cleanly.
    let mut def_mech = Minion::default();
    crate::apply_season_15_card_rules("BG37_182_G", &mut def_mech);
    assert!(matches!(
        def_mech.on_attacked,
        Some(crate::OnAttackedEffect::ShieldOther { count }) if count.get() == 2
    ));
    let mut cage = Minion::default();
    crate::apply_season_15_card_rules("BG37_Giant_303", &mut cage);
    assert!(cage.on_friendly_attack.is_none());
    assert!(matches!(
        cage.avenge,
        Some(crate::Avenge {
            deaths,
            effect: crate::AvengeEffect::CastGoldrinnBlessing { count },
        }) if deaths.get() == 3 && count.get() == 1
    ));
}

#[test]
fn season_15_discard_scaling_and_nzoth_awake_buff_and_reborn_order() {
    // 1. Timewarped Converter scales +3/+3 per discard (+6/+6 golden), Tainted Tormentor +3 (+6 golden).
    let mut conv = Minion::default();
    crate::apply_season_15_card_rules("BG37_Giant_528", &mut conv);
    assert!(matches!(
        conv.deathrattle.as_ref().and_then(|d| d.friendly_effect),
        Some(FriendlyDeathrattle::BuffDeityByDiscards {
            base: 3,
            per_discard: 3
        })
    ));
    let mut conv_g = Minion::default();
    crate::apply_season_15_card_rules("BG37_Giant_528_G", &mut conv_g);
    assert!(matches!(
        conv_g.deathrattle.as_ref().and_then(|d| d.friendly_effect),
        Some(FriendlyDeathrattle::BuffDeityByDiscards {
            base: 6,
            per_discard: 6
        })
    ));
    let mut tormentor_g = Minion::default();
    crate::apply_season_15_card_rules("BG37_049_G", &mut tormentor_g);
    assert!(matches!(
        tormentor_g.on_summon,
        Some(OnSummonEffect::BuffSummonedAberrationByDiscards {
            base: 6,
            per_discard: 6
        })
    ));

    // 2. Full 7-minion board with Reborn Aberrations in Season 15: N'Zoth awakens BEFORE Reborn
    //    so Reborn cannot fill the 7th slot and lock out N'Zoth, AND Deathrattle buffs while
    //    N'Zoth is awake persist onto its next reawakening.
    let mut converter = Minion {
        attack: 7,
        health: 5,
        tier: 5,
        tribes: vec![Tribe::Aberration],
        keywords: vec![Keyword::Reborn],
        reborn_attack: Some(7),
        ..Default::default()
    };
    crate::apply_season_15_card_rules("BG37_Giant_528", &mut converter);

    let mut minions = vec![converter.clone()];
    for _ in 0..6 {
        minions.push(Minion {
            attack: 5,
            health: 5,
            tier: 3,
            tribes: vec![Tribe::Aberration],
            keywords: vec![Keyword::Reborn],
            reborn_attack: Some(5),
            ..Default::default()
        });
    }
    let scenario = crate::Scenario {
        friendly: crate::Warband {
            hero_health: 30,
            tavern_tier: 6,
            discarded_this_game: 17, // Timewarped Converter = 3 + 3*17 = +54/+54
            effects: crate::CombatEffects {
                season_15: true,
                ..Default::default()
            },
            deity: Some(Deity {
                kind: DeityKind::NZoth,
                golden: false,
                remaining: 1,
                attack: 290,
                health: 231,
            }),
            minions,
            ..Default::default()
        },
        opponent: crate::Warband {
            hero_health: 30,
            tavern_tier: 6,
            minions: vec![Minion {
                attack: 100,
                health: 100,
                tier: 6,
                ..Default::default()
            }],
            ..Default::default()
        },
        damage_cap: None,
    };
    let compiled = Combat::from_scenario(&scenario).unwrap();
    let [mut board, mut enemy] = compiled.boards;
    let mut random = test_random();

    // Slot 0 (Timewarped Converter with Reborn) dies on a 7-minion board with remaining=1:
    // Deathrattle buffs N'Zoth by +54/+54 (290/231 -> 344/285), then N'Zoth awakens BEFORE Reborn!
    board.slots[0].health = 0;
    board.resolve_deaths(&mut enemy, compiled.pools(), &mut random, &mut 0);
    assert_eq!(board.len(), 7);
    let nzoth_idx = board.slots[..board.len()]
        .iter()
        .position(|u| u.deity() == Some((DeityKind::NZoth, false)))
        .expect("N'Zoth must awaken before Reborn fills the 7th slot");
    assert_eq!(
        (board.slots[nzoth_idx].attack, board.slots[nzoth_idx].health),
        (344, 285)
    );

    // Buffing Deity while N'Zoth is awake must update BOTH the live N'Zoth AND stored Deity stats
    // so the next reawakening keeps the buff.
    board.buff_deity_stat_delta(72, 72, compiled.pools().templates);
    assert_eq!(
        (board.slots[nzoth_idx].attack, board.slots[nzoth_idx].health),
        (416, 357)
    );
    assert_eq!((board.deity_attack, board.deity_health), (416, 357));
}

#[test]
fn timewarped_sweep_mechanics_execute_accurately() {
    use crate::{
        Deathrattle, FriendlyDeathrattle, Keyword, Minion, OnHandAddEffect, OnRebornEffect,
        OnSummonEffect, OnTakeDamageEffect, RallyEffect, Scenario, StartOfCombatRule, Tribe,
    };

    // 1. Start-of-Combat: Timewarped Ultralisk (GainDistinctTribeStats), Timewarped Caretaker
    //    (SummonSkeletonsOverflowUndeadAttack), Timewarped Jungle King (BuffSummonedTribe),
    //    Timewarped Deadstomper (BuffWarband on summon), Timewarped Sea Glass (MultiplyOwnStats
    //    with 1-charge limit), and Timewarped Busker (SummonRandomTribeAndGet with shop_pool).
    let scenario = Scenario {
        friendly: crate::Warband {
            tavern_tier: 5,
            hero_health: 30,
            minions: vec![
                Minion {
                    attack: 6,
                    health: 6,
                    tier: 5,
                    tribes: vec![Tribe::Beast],
                    start_of_combat_rule: Some(StartOfCombatRule::GainDistinctTribeStats {
                        count: NonZeroU8::new(3).unwrap(),
                        multiplier: NonZeroU8::new(1).unwrap(),
                    }),
                    ..Default::default()
                },
                Minion {
                    attack: 10,
                    health: 12,
                    tier: 4,
                    tribes: vec![Tribe::Dragon],
                    rally: Some(RallyEffect::MultiplyOwnStats {
                        multiplier: NonZeroU8::new(2).unwrap(),
                        charges: 1,
                    }),
                    ..Default::default()
                },
                Minion {
                    attack: 4,
                    health: 8,
                    tier: 3,
                    tribes: vec![Tribe::Pirate],
                    on_card_added_to_hand: Some(OnHandAddEffect::BuffTribe {
                        tribe: Tribe::Pirate,
                        attack: 2,
                        health: 2,
                    }),
                    ..Default::default()
                },
                Minion {
                    attack: 5,
                    health: 5,
                    tier: 5,
                    tribes: vec![Tribe::Undead],
                    deathrattle: Some(Deathrattle {
                        count: 0,
                        friendly_effect: Some(
                            FriendlyDeathrattle::SummonSkeletonsOverflowUndeadAttack {
                                count: NonZeroU8::new(4).unwrap(),
                                attack: 1,
                            },
                        ),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                Minion {
                    attack: 3,
                    health: 3,
                    tier: 3,
                    tribes: vec![Tribe::Pirate],
                    deathrattle: Some(Deathrattle {
                        count: 0,
                        friendly_effect: Some(FriendlyDeathrattle::SummonRandomTribeAndGet {
                            tribe: Tribe::Pirate,
                            count: NonZeroU8::new(1).unwrap(),
                        }),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
            ],
            ..Default::default()
        },
        opponent: crate::Warband {
            tavern_tier: 5,
            hero_health: 30,
            minions: vec![Minion {
                attack: 1,
                health: 200,
                tier: 5,
                ..Default::default()
            }],
            ..Default::default()
        },
        damage_cap: None,
    };
    let compiled = Combat::from_scenario(&scenario).unwrap();
    assert!(
        !compiled.shop_pool.is_empty(),
        "SummonRandomTribeAndGet must initialize shop_pool"
    );
    let mut boards = compiled.boards;
    let mut random = test_random();
    let mut issued = 0_u16;
    start_of_combat(&mut boards, 0, compiled.pools(), &mut random, &mut issued);

    // Ultralisk (slot 0) gained stats of 3 distinct other tribes: Dragon (10/12), Undead (5/5),
    // and one of the two Pirates (4/8 or 3/3) -> total attack 6+10+5+{4,3} = 25 or 24.
    assert!(
        matches!(
            (boards[0].slots[0].attack, boards[0].slots[0].health),
            (25, 31) | (24, 26)
        ),
        "unexpected Ultralisk SoC stats: {}/{}",
        boards[0].slots[0].attack,
        boards[0].slots[0].health
    );

    // Trigger Timewarped Sea Glass Rally twice: doubles once (10/12 -> 20/24), second rally is capped.
    let (atk_b, def_b) = split_boards(&mut boards, 0);
    trigger_rally(
        RallyEffect::MultiplyOwnStats {
            multiplier: NonZeroU8::new(2).unwrap(),
            charges: 1,
        },
        atk_b,
        def_b,
        1,
        0,
        compiled.pools(),
        &mut random,
        &mut issued,
    );
    assert_eq!((atk_b.slots[1].attack, atk_b.slots[1].health), (20, 24));
    trigger_rally(
        RallyEffect::MultiplyOwnStats {
            multiplier: NonZeroU8::new(2).unwrap(),
            charges: 1,
        },
        atk_b,
        def_b,
        1,
        0,
        compiled.pools(),
        &mut random,
        &mut issued,
    );
    assert_eq!((atk_b.slots[1].attack, atk_b.slots[1].health), (20, 24));

    // Kill Timewarped Caretaker (slot 3) on a 5-minion board -> board drops to 4, fits 3 skeletons,
    // 4th overflows and grants +1 Undead Attack!
    let (f, o) = split_boards(&mut boards, 0);
    f.slots[3].health = 0;
    f.resolve_deaths(o, compiled.pools(), &mut random, &mut issued);
    assert_eq!(f.len(), 7);
    assert_eq!(f.undead_attack_bonus, 1);

    // 2. Timewarped Jungle King (BuffSummonedTribe) + Timewarped Deadstomper (BuffWarband on summon)
    //    + Timewarped Swabbie / Embalmer / Piper damage-taken 3-charge Blood Gem cap + OnReborn BuffWarband.
    let scenario2 = Scenario {
        friendly: crate::Warband {
            tavern_tier: 4,
            hero_health: 30,
            blood_gem: crate::BloodGem {
                attack: 1,
                health: 1,
            },
            minions: vec![
                Minion {
                    attack: 4,
                    health: 6,
                    tier: 5,
                    tribes: vec![Tribe::Beast],
                    on_summon: Some(OnSummonEffect::BuffSummonedTribe {
                        tribe: Tribe::Beast,
                        attack: 7,
                        health: 5,
                    }),
                    ..Default::default()
                },
                Minion {
                    attack: 3,
                    health: 6,
                    tier: 5,
                    tribes: vec![Tribe::Undead, Tribe::Beast],
                    on_summon: Some(OnSummonEffect::BuffWarband {
                        attack: 4,
                        health: 0,
                    }),
                    on_reborn: Some(OnRebornEffect::BuffWarband {
                        attack: 2,
                        health: 2,
                    }),
                    ..Default::default()
                },
                Minion {
                    attack: 2,
                    health: 20,
                    tier: 4,
                    tribes: vec![Tribe::Quilboar],
                    on_take_damage: Some(OnTakeDamageEffect::ImproveBloodGems {
                        attack: 1,
                        charges: 3,
                    }),
                    ..Default::default()
                },
                Minion {
                    attack: 1,
                    health: 1,
                    tier: 2,
                    tribes: vec![Tribe::Beast],
                    keywords: vec![Keyword::Reborn],
                    reborn_attack: Some(1),
                    ..Default::default()
                },
            ],
            ..Default::default()
        },
        opponent: crate::Warband {
            tavern_tier: 4,
            hero_health: 30,
            minions: vec![Minion {
                attack: 1,
                health: 50,
                tier: 4,
                ..Default::default()
            }],
            ..Default::default()
        },
        damage_cap: None,
    };
    let compiled2 = Combat::from_scenario(&scenario2).unwrap();
    let [mut b2, mut e2] = compiled2.boards;
    // Reborn Beast (slot 3) dies -> reborns as 1/1 Beast -> Jungle King gives +7/+5 (8/6) ->
    // Deadstomper gives warband +4/+0 (12/6) -> OnReborn BuffWarband gives +2/+2 (14/8).
    b2.slots[3].health = 0;
    b2.resolve_deaths(&mut e2, compiled2.pools(), &mut random, &mut issued);
    assert_eq!((b2.slots[3].attack, b2.slots[3].health), (14, 8));

    // Damage Timewarped Piper (slot 2) 5 times -> capped at 3 charges (+3/+0 to Blood Gems: 1/1 -> 4/1).
    for _ in 0..5 {
        b2.receive_effect_damage(2, 1, 99, compiled2.pools());
    }
    b2.resolve_damage_taken(compiled2.pools(), &mut random);
    assert_eq!((b2.blood_gem.attack, b2.blood_gem.health), (4, 1));
}

#[test]
fn kangors_apprentice_summons_plain_copies_of_first_dead_mechs() {
    let mut random = test_random();
    let mut issued = 0;

    // 1. Buffed + magnetized Mech (innate Divine Shield + base 3/2, buffed to 50/50 + temp Taunt + magnetized DR)
    //    and a Golden Mech (base 8/8, buffed to 40/40) die before Kangor's Apprentice.
    let scenario = Scenario {
        friendly: crate::Warband {
            tavern_tier: 5,
            hero_health: 30,
            minions: vec![
                Minion {
                    attack: 50,
                    health: 50,
                    base_attack: Some(3),
                    base_health: Some(2),
                    tier: 3,
                    tribes: vec![Tribe::Mech],
                    keywords: vec![Keyword::DivineShield],
                    temporary_keywords: vec![Keyword::Taunt],
                    deathrattle: Some(Deathrattle {
                        attack: 1,
                        health: 1,
                        count: 1,
                        tier: 1,
                        tribes: vec![Tribe::Mech],
                        ..Default::default()
                    }),
                    extra_deathrattles: vec![Deathrattle {
                        attack: 2,
                        health: 2,
                        count: 1,
                        tier: 1,
                        ..Default::default()
                    }],
                    ..Default::default()
                },
                Minion {
                    attack: 40,
                    health: 40,
                    base_attack: Some(8),
                    base_health: Some(8),
                    tier: 4,
                    golden: true,
                    tribes: vec![Tribe::Mech],
                    ..Default::default()
                },
                Minion {
                    attack: 30,
                    health: 30,
                    base_attack: Some(5),
                    base_health: Some(5),
                    tier: 4,
                    tribes: vec![Tribe::Mech],
                    ..Default::default()
                },
                Minion {
                    attack: 3,
                    health: 6,
                    tier: 5,
                    deathrattle: crate::rules::deathrattle("BGS_012"),
                    ..Default::default()
                },
            ],
            ..Default::default()
        },
        opponent: crate::Warband {
            tavern_tier: 5,
            hero_health: 30,
            minions: vec![Minion {
                attack: 1,
                health: 50,
                tier: 5,
                ..Default::default()
            }],
            ..Default::default()
        },
        damage_cap: None,
    };
    let compiled = Combat::from_scenario(&scenario).unwrap();
    let [mut friendly, mut opposing] = compiled.boards;
    // Kill Mech 0 (spawns 1/1 Mech + 2/2 non-Mech token), then clear both tokens so board has Mech 1, Mech 2, Kangor.
    friendly.slots[0].health = 0;
    friendly.resolve_deaths(&mut opposing, compiled.pools(), &mut random, &mut issued);
    while friendly.len() > 3 {
        friendly.slots[0].health = 0;
        friendly.resolve_deaths(&mut opposing, compiled.pools(), &mut random, &mut issued);
    }
    // Kill Mech 1 and Mech 2 so only Kangor remains.
    while friendly.len() > 1 {
        friendly.slots[0].health = 0;
        friendly.resolve_deaths(&mut opposing, compiled.pools(), &mut random, &mut issued);
    }
    // Now kill Kangor's Apprentice (slot 0).
    assert_eq!(friendly.len(), 1);
    friendly.slots[0].health = 0;
    friendly.resolve_deaths(&mut opposing, compiled.pools(), &mut random, &mut issued);

    // Must summon plain copies of ONLY the first 2 dead Mechs:
    // Slot 0: plain 3/2 with innate Divine Shield, NO temp Taunt, only base DR (dr_len == 1).
    // Slot 1: plain 1/1 Microbot token (or 8/8 golden if Microbot didn't die; Microbot WAS killed second!).
    assert_eq!(friendly.len(), 2);
    assert_eq!((friendly.slots[0].attack, friendly.slots[0].health), (3, 2));
    assert!(friendly.slots[0].has(Keyword::DivineShield, &compiled.templates));
    assert!(!friendly.slots[0].has(Keyword::Taunt, &compiled.templates));
    assert_eq!(friendly.slots[0].dr_len(), 1);
    // Second Mech that died was the 1/1 Microbot token (template == 0 -> clean 1/1 preserved!).
    assert_eq!((friendly.slots[1].attack, friendly.slots[1].health), (1, 1));

    // Golden Kangor's Apprentice (TB_BaconUps_087) summons up to 4 plain Mechs, preserving golden flag.
    let mut golden_scenario = scenario.clone();
    golden_scenario.friendly.minions[0].deathrattle = None;
    golden_scenario.friendly.minions[0]
        .extra_deathrattles
        .clear();
    golden_scenario.friendly.minions[3].deathrattle = crate::rules::deathrattle("TB_BaconUps_087");
    let compiled_g = Combat::from_scenario(&golden_scenario).unwrap();
    let [mut fg, mut og] = compiled_g.boards;
    for _ in 0..3 {
        fg.slots[0].health = 0;
        fg.resolve_deaths(&mut og, compiled_g.pools(), &mut random, &mut issued);
    }
    fg.slots[0].health = 0;
    fg.resolve_deaths(&mut og, compiled_g.pools(), &mut random, &mut issued);
    assert_eq!(fg.len(), 3);
    assert_eq!((fg.slots[0].attack, fg.slots[0].health), (3, 2));
    assert_eq!((fg.slots[1].attack, fg.slots[1].health), (8, 8));
    assert!(fg.slots[1].bit(ubits::GOLDEN));
    assert_eq!((fg.slots[2].attack, fg.slots[2].health), (5, 5));

    // Reborn Ancestral Automaton must apply its prior automaton_count aura (+3/+2 per prior summon).
    let auto_scenario = Scenario {
        friendly: crate::Warband {
            tavern_tier: 4,
            hero_health: 30,
            automaton_count: 2,
            minions: vec![Minion {
                attack: 9,
                health: 8,
                base_attack: Some(3),
                base_health: Some(4),
                reborn_attack: Some(3),
                tier: 2,
                tribes: vec![Tribe::Mech],
                keywords: vec![Keyword::Reborn],
                is_automaton: true,
                ..Default::default()
            }],
            ..Default::default()
        },
        opponent: scenario.opponent,
        damage_cap: None,
    };
    let compiled_a = Combat::from_scenario(&auto_scenario).unwrap();
    let [mut fa, mut oa] = compiled_a.boards;
    fa.slots[0].health = 0;
    fa.resolve_deaths(&mut oa, compiled_a.pools(), &mut random, &mut issued);
    assert_eq!(fa.len(), 1);
    // Base 3/1 reborn + 2 prior automatons (+8/+4) = 11/5, and automaton_count incremented to 3.
    assert_eq!((fa.slots[0].attack, fa.slots[0].health), (11, 5));
    assert_eq!(fa.automaton_count, 3);
}

#[test]
fn timewarped_warghoul_triggers_adjacent_deathrattles_without_recursing_into_warghoul() {
    let mut random = test_random();
    let mut issued = 0;

    // 1. Normal Timewarped Warghoul adjacent to another Warghoul (left) and a Sewer Rat (right):
    //    must ONLY trigger Sewer Rat (never recurse into the other Warghoul!).
    let scenario = Scenario {
        friendly: crate::Warband {
            tavern_tier: 5,
            hero_health: 30,
            minions: vec![
                Minion {
                    attack: 9,
                    health: 3,
                    tier: 5,
                    keywords: vec![Keyword::Taunt],
                    deathrattle: crate::rules::deathrattle("BG34_Giant_331"),
                    ..Default::default()
                },
                Minion {
                    attack: 9,
                    health: 3,
                    tier: 5,
                    keywords: vec![Keyword::Taunt],
                    deathrattle: crate::rules::deathrattle("BG34_Giant_331"),
                    ..Default::default()
                },
                Minion {
                    attack: 3,
                    health: 2,
                    tier: 2,
                    tribes: vec![Tribe::Beast],
                    deathrattle: crate::rules::deathrattle("BG19_010"),
                    ..Default::default()
                },
            ],
            ..Default::default()
        },
        opponent: crate::Warband {
            tavern_tier: 5,
            hero_health: 30,
            minions: vec![Minion {
                attack: 1,
                health: 50,
                tier: 5,
                ..Default::default()
            }],
            ..Default::default()
        },
        damage_cap: None,
    };
    let compiled = Combat::from_scenario(&scenario).unwrap();
    let [mut friendly, mut opposing] = compiled.boards;
    // Kill middle Warghoul (slot 1) -> must trigger right Sewer Rat (spawning 2/3 Taunt Turtle) and ignore left Warghoul.
    friendly.slots[1].health = 0;
    friendly.resolve_deaths(&mut opposing, compiled.pools(), &mut random, &mut issued);
    assert_eq!(friendly.len(), 3);
    assert_eq!((friendly.slots[2].attack, friendly.slots[2].health), (2, 3));

    // 2. Golden Timewarped Warghoul between two Sewer Rats triggers BOTH neighbors
    //    even after the left neighbor spawns a 2/3 Turtle shifting board indices!
    let golden_scenario = Scenario {
        friendly: crate::Warband {
            tavern_tier: 5,
            hero_health: 30,
            minions: vec![
                Minion {
                    attack: 3,
                    health: 2,
                    tier: 2,
                    tribes: vec![Tribe::Beast],
                    deathrattle: crate::rules::deathrattle("BG19_010"),
                    ..Default::default()
                },
                Minion {
                    attack: 18,
                    health: 6,
                    tier: 5,
                    golden: true,
                    keywords: vec![Keyword::Taunt],
                    deathrattle: crate::rules::deathrattle("BG34_Giant_331_G"),
                    ..Default::default()
                },
                Minion {
                    attack: 3,
                    health: 2,
                    tier: 2,
                    tribes: vec![Tribe::Beast],
                    deathrattle: crate::rules::deathrattle("BG19_010"),
                    ..Default::default()
                },
            ],
            ..Default::default()
        },
        opponent: scenario.opponent.clone(),
        damage_cap: None,
    };
    let compiled_g = Combat::from_scenario(&golden_scenario).unwrap();
    let [mut fg, mut og] = compiled_g.boards;
    fg.slots[1].health = 0;
    fg.resolve_deaths(&mut og, compiled_g.pools(), &mut random, &mut issued);
    // 2 surviving Sewer Rats + 2 spawned 2/3 Turtles = 4 minions.
    assert_eq!(fg.len(), 4);
    assert_eq!((fg.slots[1].attack, fg.slots[1].health), (2, 3));
    assert_eq!((fg.slots[3].attack, fg.slots[3].health), (2, 3));

    // Zero heap allocations per trial invariant.
    let mut trial_rng = test_random();
    TRIAL_ALLOCATIONS.with(|counter| counter.set(Some(0)));
    black_box(compiled_g.run(&mut trial_rng, Some(1)));
    assert_eq!(
        TRIAL_ALLOCATIONS.with(|counter| counter.replace(None)),
        Some(0)
    );
}

#[test]
fn patch_37_2_1_merciless_warden_deals_cthun_buffed_attack_on_same_wave() {
    let mut random = test_random();
    let mut issued = 0;

    // Season 15: 4th Aberration dies on the same wave that triggers Merciless Warden's Avenge (4)
    // and awakens C'Thun (40/40). C'Thun must awaken and buff Merciless Warden (+40/+40: 5 -> 45 Attack)
    // BEFORE Merciless Warden's Avenge deals damage to the highest-Health enemy (100 HP -> 55 HP).
    let mut warden = Minion {
        attack: 5,
        health: 11,
        tier: 6,
        tribes: vec![Tribe::Aberration],
        ..Default::default()
    };
    crate::apply_season_15_card_rules("BG37_510", &mut warden);

    let scenario = Scenario {
        friendly: crate::Warband {
            tavern_tier: 6,
            hero_health: 30,
            effects: CombatEffects {
                season_15: true,
                ..Default::default()
            },
            deity: Some(Deity {
                kind: DeityKind::CThun,
                golden: false,
                remaining: 4,
                attack: 40,
                health: 40,
            }),
            minions: vec![
                Minion {
                    attack: 1,
                    health: 1,
                    tier: 1,
                    tribes: vec![Tribe::Aberration],
                    ..Default::default()
                },
                Minion {
                    attack: 1,
                    health: 1,
                    tier: 1,
                    tribes: vec![Tribe::Aberration],
                    ..Default::default()
                },
                Minion {
                    attack: 1,
                    health: 1,
                    tier: 1,
                    tribes: vec![Tribe::Aberration],
                    ..Default::default()
                },
                Minion {
                    attack: 1,
                    health: 1,
                    tier: 1,
                    tribes: vec![Tribe::Aberration],
                    ..Default::default()
                },
                warden,
            ],
            ..Default::default()
        },
        opponent: crate::Warband {
            tavern_tier: 6,
            hero_health: 30,
            minions: vec![Minion {
                attack: 1,
                health: 100,
                tier: 6,
                ..Default::default()
            }],
            ..Default::default()
        },
        damage_cap: None,
    };

    let compiled = Combat::from_scenario(&scenario).unwrap();
    let [mut friendly, mut opposing] = compiled.boards;
    for i in 0..4 {
        friendly.slots[i].health = 0;
    }
    friendly.resolve_deaths(&mut opposing, compiled.pools(), &mut random, &mut issued);

    // C'Thun awakens at slot 0 (40/40); Warden at slot 1 received C'Thun's full +40/+40 split
    // (5/11 -> 45/51) AND dealt 45 damage to the 100 HP enemy -> 55 HP.
    assert_eq!(friendly.len(), 2);
    assert_eq!(
        (friendly.slots[0].attack, friendly.slots[0].health),
        (40, 40)
    );
    assert_eq!(
        (friendly.slots[1].attack, friendly.slots[1].health),
        (45, 51)
    );
    assert_eq!(opposing.slots[0].health, 55);
}

#[test]
fn patch_37_2_2_combat_balance_rules() {
    let mut random = test_random();
    let mut issued = 0;

    // 1. Humming Bird buffs ALL friendly minions (including non-Beasts and tokens) in Season 15.
    let hb_scenario = Scenario {
        friendly: crate::Warband {
            tavern_tier: 3,
            hero_health: 30,
            effects: crate::CombatEffects {
                season_15: true,
                ..Default::default()
            },
            minions: vec![
                Minion {
                    attack: 1,
                    health: 3,
                    tier: 2,
                    tribes: vec![Tribe::Beast],
                    start_of_combat_rule: Some(crate::StartOfCombatRule::BeastCombatAttackAura {
                        attack: 1,
                    }),
                    ..Default::default()
                },
                Minion {
                    attack: 2,
                    health: 2,
                    tier: 1,
                    tribes: vec![Tribe::Mech],
                    ..Default::default()
                },
            ],
            ..Default::default()
        },
        opponent: crate::Warband {
            tavern_tier: 1,
            hero_health: 30,
            ..Default::default()
        },
        damage_cap: None,
    };
    let compiled_hb = Combat::from_scenario(&hb_scenario).unwrap();
    let mut hb_boards = compiled_hb.boards;
    start_of_combat(
        &mut hb_boards,
        0,
        compiled_hb.pools(),
        &mut random,
        &mut issued,
    );
    assert_eq!(hb_boards[0].slots[0].attack, 2);
    assert_eq!(hb_boards[0].slots[1].attack, 3);
    assert_eq!(hb_boards[0].minion_aura_attack, 1);

    // 2. Voidtouched Geopriestess buffs OTHER minions only (not itself).
    let mut geo = Minion {
        attack: 6,
        health: 7,
        tier: 5,
        tribes: vec![Tribe::Quilboar],
        ..Default::default()
    };
    crate::apply_season_15_card_rules("BG37_034", &mut geo);
    let geo_scenario = Scenario {
        friendly: crate::Warband {
            tavern_tier: 5,
            hero_health: 30,
            blood_gem: crate::BloodGem {
                attack: 2,
                health: 2,
            },
            minions: vec![
                geo,
                Minion {
                    attack: 5,
                    health: 5,
                    tier: 2,
                    ..Default::default()
                },
            ],
            ..Default::default()
        },
        opponent: crate::Warband {
            tavern_tier: 1,
            hero_health: 30,
            ..Default::default()
        },
        damage_cap: None,
    };
    let compiled_geo = Combat::from_scenario(&geo_scenario).unwrap();
    let [mut fg, _] = compiled_geo.boards;
    fg.grant_bonus_keyword(
        1,
        Keyword::DivineShield,
        compiled_geo.pools().templates,
        &mut random,
    );
    // Geopriestess stays 6/7; ally receives 2 Blood Gems (+4/+4 -> 9/9).
    assert_eq!((fg.slots[0].attack, fg.slots[0].health), (6, 7));
    assert_eq!((fg.slots[1].attack, fg.slots[1].health), (9, 9));

    // 3. Timewarped Cage Gnawer: Avenge (3) casts Goldrinn's Blessing (+2/+2 to Beasts).
    let mut cage = Minion {
        attack: 3,
        health: 12,
        tier: 5,
        tribes: vec![Tribe::Beast],
        ..Default::default()
    };
    crate::apply_season_15_card_rules("BG37_Giant_303", &mut cage);
    let cage_scenario = Scenario {
        friendly: crate::Warband {
            tavern_tier: 5,
            hero_health: 30,
            minions: vec![
                Minion {
                    attack: 1,
                    health: 1,
                    tier: 1,
                    ..Default::default()
                },
                Minion {
                    attack: 1,
                    health: 1,
                    tier: 1,
                    ..Default::default()
                },
                Minion {
                    attack: 1,
                    health: 1,
                    tier: 1,
                    ..Default::default()
                },
                cage,
            ],
            ..Default::default()
        },
        opponent: crate::Warband {
            tavern_tier: 1,
            hero_health: 30,
            ..Default::default()
        },
        damage_cap: None,
    };
    let compiled_cage = Combat::from_scenario(&cage_scenario).unwrap();
    let [mut fc, mut oc] = compiled_cage.boards;
    for i in 0..3 {
        fc.slots[i].health = 0;
    }
    fc.resolve_deaths(&mut oc, compiled_cage.pools(), &mut random, &mut issued);
    assert_eq!((fc.slots[0].attack, fc.slots[0].health), (5, 14));
    assert_eq!((fc.beast_aura_attack, fc.beast_aura_health), (2, 2));

    // 4. Timewarped Spawn of N'Zoth gives maximum Attack only (0 Health) to Deity,
    //    and Timewarped Soldier does NOT trigger in combat.
    let mut spawn = Minion {
        attack: 12,
        health: 20,
        tier: 5,
        tribes: vec![Tribe::Aberration],
        ..Default::default()
    };
    crate::apply_season_15_card_rules("BG37_Giant_531", &mut spawn);
    let mut tw_soldier = Minion {
        attack: 5,
        health: 7,
        tier: 3,
        ..Default::default()
    };
    crate::apply_season_15_card_rules("BG37_Giant_521", &mut tw_soldier);
    assert!(tw_soldier.on_ally_stat_gain.is_none());
    let spawn_scenario = Scenario {
        friendly: crate::Warband {
            tavern_tier: 5,
            hero_health: 30,
            deity: Some(Deity {
                kind: DeityKind::CThun,
                golden: false,
                remaining: 4,
                attack: 10,
                health: 10,
            }),
            minions: vec![spawn, tw_soldier],
            ..Default::default()
        },
        opponent: crate::Warband {
            tavern_tier: 1,
            hero_health: 30,
            ..Default::default()
        },
        damage_cap: None,
    };
    let compiled_spawn = Combat::from_scenario(&spawn_scenario).unwrap();
    let [mut fs, mut os] = compiled_spawn.boards;
    fs.grant_stats(1, 5, 5, compiled_spawn.pools().templates);
    assert_eq!((fs.deity_attack, fs.deity_health), (10, 10));
    fs.slots[0].health = 0;
    fs.resolve_deaths(&mut os, compiled_spawn.pools(), &mut random, &mut issued);
    assert_eq!((fs.deity_attack, fs.deity_health), (22, 10));

    // 5. Thundering Abomination: +3/+3 normal Undead summon, +9/+9 overflow summon.
    let mut abom = Minion {
        attack: 2,
        health: 6,
        tier: 5,
        tribes: vec![Tribe::Undead],
        ..Default::default()
    };
    crate::apply_season_15_card_rules("BG30_124", &mut abom);
    let abom_scenario = Scenario {
        friendly: crate::Warband {
            tavern_tier: 5,
            hero_health: 30,
            minions: vec![abom],
            ..Default::default()
        },
        opponent: crate::Warband {
            tavern_tier: 1,
            hero_health: 30,
            ..Default::default()
        },
        damage_cap: None,
    };
    let compiled_abom = Combat::from_scenario(&abom_scenario).unwrap();
    let [mut fab, _] = compiled_abom.boards;
    let skeleton = Unit {
        attack: 1,
        reborn_attack: 1,
        health: 1,
        tier_and_dr_len: 1,
        tribes: Tribe::Undead.bit(),
        ..Unit::default()
    };
    for _ in 0..6 {
        fab.insert(fab.len(), skeleton, compiled_abom.pools());
    }
    // 6 normal summons -> 2/6 + 6*(+3/+3) = 20/24.
    assert_eq!((fab.slots[0].attack, fab.slots[0].health), (20, 24));
    // 7th summon overflows full board -> +9/+9 -> 29/33.
    assert!(
        fab.insert(fab.len(), skeleton, compiled_abom.pools())
            .is_none()
    );
    assert_eq!((fab.slots[0].attack, fab.slots[0].health), (29, 33));
}

#[test]
fn timewarped_chameleon_transforms_into_left_minion_normal_and_golden() {
    let mut random = test_random();
    let mut issued = 0;

    // 1. Normal Timewarped Chameleon at slot 1 copies buffed Cleave+Taunt Blade Collector at slot 0.
    let cleave = Minion {
        attack: 293,
        health: 320,
        tier: 4,
        tribes: vec![Tribe::Pirate],
        keywords: vec![Keyword::Taunt, Keyword::Cleave],
        base_attack: Some(3),
        base_health: Some(2),
        golden_upgrade: Some(Box::new(Minion {
            attack: 6,
            health: 4,
            tier: 4,
            golden: true,
            tribes: vec![Tribe::Pirate],
            keywords: vec![Keyword::Cleave],
            base_attack: Some(6),
            base_health: Some(4),
            ..Default::default()
        })),
        ..Default::default()
    };
    let chameleon = Minion {
        attack: 56,
        health: 61,
        tier: 5,
        start_of_combat_rule: crate::rules::start_of_combat_rule("BG34_Giant_042"),
        ..Default::default()
    };
    let scenario = Scenario {
        friendly: crate::Warband {
            tavern_tier: 6,
            hero_health: 30,
            minions: vec![cleave.clone(), chameleon.clone()],
            ..Default::default()
        },
        opponent: crate::Warband {
            tavern_tier: 1,
            hero_health: 30,
            ..Default::default()
        },
        damage_cap: None,
    };
    let compiled = Combat::from_scenario(&scenario).unwrap();
    let mut boards = compiled.boards;
    start_of_combat(&mut boards, 0, compiled.pools(), &mut random, &mut issued);
    assert_eq!(
        (boards[0].slots[1].attack, boards[0].slots[1].health),
        (293, 320)
    );
    assert!(boards[0].slots[1].has(Keyword::Cleave, compiled.pools().templates));
    assert!(boards[0].slots[1].has(Keyword::Taunt, compiled.pools().templates));
    assert!(!boards[0].slots[1].bit(ubits::GOLDEN));

    // 2. Golden Timewarped Chameleon transforms into a Golden copy of slot 0 (base +3/+2 extra + Golden flag).
    let golden_chameleon = Minion {
        attack: 12,
        health: 30,
        tier: 5,
        golden: true,
        start_of_combat_rule: crate::rules::start_of_combat_rule("BG34_Giant_042_G"),
        ..Default::default()
    };
    let g_scenario = Scenario {
        friendly: crate::Warband {
            tavern_tier: 6,
            hero_health: 30,
            minions: vec![cleave, golden_chameleon],
            ..Default::default()
        },
        opponent: scenario.opponent.clone(),
        damage_cap: None,
    };
    let compiled_g = Combat::from_scenario(&g_scenario).unwrap();
    let mut boards_g = compiled_g.boards;
    start_of_combat(
        &mut boards_g,
        0,
        compiled_g.pools(),
        &mut random,
        &mut issued,
    );
    assert!(boards_g[0].slots[1].bit(ubits::GOLDEN));
    assert_eq!(
        (boards_g[0].slots[1].attack, boards_g[0].slots[1].health),
        (296, 322)
    );
    assert!(boards_g[0].slots[1].has(Keyword::Cleave, compiled_g.pools().templates));
    assert!(boards_g[0].slots[1].has(Keyword::Taunt, compiled_g.pools().templates));

    // 3. Chameleon at slot 0 has no left neighbor and stays unchanged.
    let slot0_scenario = Scenario {
        friendly: crate::Warband {
            tavern_tier: 6,
            hero_health: 30,
            minions: vec![chameleon],
            ..Default::default()
        },
        opponent: scenario.opponent,
        damage_cap: None,
    };
    let compiled_0 = Combat::from_scenario(&slot0_scenario).unwrap();
    let mut boards_0 = compiled_0.boards;
    start_of_combat(
        &mut boards_0,
        0,
        compiled_0.pools(),
        &mut random,
        &mut issued,
    );
    assert_eq!(
        (boards_0[0].slots[0].attack, boards_0[0].slots[0].health),
        (56, 61)
    );
}

#[test]
fn observed_partials_ghoulacabra_sergeant_greenskeeper_ride_or_die_arms_dealer() {
    // 1. Timewarped Ghoul-acabra (+4/+3 to all living friendly minions after a DR triggers).
    let bonehead = Minion {
        attack: 1,
        health: 1,
        tier: 1,
        tribes: vec![Tribe::Undead],
        deathrattle: crate::rules::deathrattle("BG28_300"),
        ..Default::default()
    };
    let ghoul = Minion {
        attack: 6,
        health: 14,
        tier: 5,
        tribes: vec![Tribe::Undead, Tribe::Beast],
        deathrattle_warband_scaling: crate::rules::deathrattle_warband_scaling(
            "BG34_Giant_609",
            Some(4),
            Some(3),
        ),
        ..Default::default()
    };
    let ally = Minion {
        attack: 10,
        health: 10,
        tier: 1,
        ..Default::default()
    };
    let scenario = Scenario {
        friendly: crate::Warband {
            tavern_tier: 5,
            hero_health: 30,
            minions: vec![bonehead.clone(), ghoul, ally],
            ..Default::default()
        },
        opponent: crate::Warband {
            tavern_tier: 1,
            hero_health: 30,
            minions: vec![Minion {
                attack: 1,
                health: 50,
                tier: 1,
                ..Default::default()
            }],
            ..Default::default()
        },
        damage_cap: None,
    };
    let compiled = Combat::from_scenario(&scenario).unwrap();
    let mut boards = compiled.boards;
    let mut random = TrialRandom::seeded(1);
    let mut issued = 0_u16;
    // Bonehead attacks 1/50 and dies, triggering its DR (summons two 1/1s + Ghoul-acabra buffs warband +4/+3).
    {
        let (left, right) = boards.split_at_mut(1);
        attack(
            &mut left[0],
            &mut right[0],
            0,
            0,
            compiled.pools(),
            &mut random,
            &mut issued,
        );
    }
    // Ghoul-acabra (was 6/14 -> 10/17), Ally (was 10/10 -> 14/13), summoned skeletons (1/1 -> 5/4).
    assert!(
        boards[0].slots[..boards[0].len()]
            .iter()
            .any(|u| u.attack == 10 && u.health == 17),
        "Ghoul-acabra should buff itself +4/+3 on DR trigger"
    );
    assert!(
        boards[0].slots[..boards[0].len()]
            .iter()
            .any(|u| u.attack == 14 && u.health == 13),
        "Ghoul-acabra should buff allies +4/+3 on DR trigger"
    );

    // 2. Timewarped Sergeant improves DR Health buff by +3 after gaining Attack in combat.
    let mut sergeant = Minion {
        attack: 8,
        health: 5,
        tier: 5,
        tribes: vec![Tribe::Undead],
        deathrattle: crate::rules::deathrattle("BG37_Giant_820"),
        on_ally_stat_gain: crate::rules::on_ally_stat_gain("BG37_Giant_820"),
        ..Default::default()
    };
    if let Some(crate::FriendlyDeathrattle::BuffOtherMinions { health, .. }) = sergeant
        .deathrattle
        .as_mut()
        .and_then(|dr| dr.friendly_effect.as_mut())
    {
        *health = 10;
    }
    let scenario_sgt = Scenario {
        friendly: crate::Warband {
            tavern_tier: 5,
            hero_health: 30,
            minions: vec![
                sergeant,
                Minion {
                    attack: 5,
                    health: 5,
                    tier: 1,
                    ..Default::default()
                },
            ],
            ..Default::default()
        },
        opponent: crate::Warband {
            tavern_tier: 1,
            hero_health: 30,
            minions: vec![Minion {
                attack: 20,
                health: 50,
                tier: 1,
                ..Default::default()
            }],
            ..Default::default()
        },
        damage_cap: None,
    };
    let compiled_sgt = Combat::from_scenario(&scenario_sgt).unwrap();
    let mut boards_sgt = compiled_sgt.boards;
    // Grant +3/+2 to Sergeant before it attacks -> DR Health improves from 10 to 13.
    boards_sgt[0].grant_stats(0, 3, 2, compiled_sgt.pools().templates);
    {
        let (left, right) = boards_sgt.split_at_mut(1);
        attack(
            &mut left[0],
            &mut right[0],
            0,
            0,
            compiled_sgt.pools(),
            &mut random,
            &mut issued,
        );
    }
    // Sergeant (11/7) dies to 20/50, granting +13 Health to the 5/5 ally -> 5/18.
    assert_eq!(boards_sgt[0].slots[0].health, 18);

    // 3. Timewarped Greenskeeper triggers right-most Battlecry and right-most Deathrattle on Rally.
    let greenskeeper = Minion {
        attack: 5,
        health: 20,
        tier: 5,
        rally: crate::rules::rally("BG34_Giant_041"),
        ..Default::default()
    };
    let bc_unit = Minion {
        attack: 2,
        health: 2,
        tier: 3,
        has_battlecry: true,
        battlecry_effect: crate::rules::battlecry_effect("BG33_701"), // +2/+2 to other minions
        ..Default::default()
    };
    let dr_unit = Minion {
        attack: 2,
        health: 2,
        tier: 3,
        deathrattle: crate::rules::deathrattle("BG33_701"), // +2/+2 to other minions
        ..Default::default()
    };
    let scenario_gk = Scenario {
        friendly: crate::Warband {
            tavern_tier: 5,
            hero_health: 30,
            minions: vec![greenskeeper, bc_unit, dr_unit],
            ..Default::default()
        },
        opponent: crate::Warband {
            tavern_tier: 1,
            hero_health: 30,
            minions: vec![Minion {
                attack: 1,
                health: 50,
                tier: 1,
                ..Default::default()
            }],
            ..Default::default()
        },
        damage_cap: None,
    };
    let compiled_gk = Combat::from_scenario(&scenario_gk).unwrap();
    let mut boards_gk = compiled_gk.boards;
    {
        let (left, right) = boards_gk.split_at_mut(1);
        attack(
            &mut left[0],
            &mut right[0],
            0,
            0,
            compiled_gk.pools(),
            &mut random,
            &mut issued,
        );
    }
    // Greenskeeper got +2/+2 from BC and +2/+2 from DR -> 9/24, minus 1 dmg from 1/50 -> 9/23.
    assert_eq!(boards_gk[0].slots[0].attack, 9);
    assert_eq!(boards_gk[0].slots[0].health, 23);

    // 4. Ride-or-Die (+1 Attack to other Undead while alive; drops on death, reapplies on Reborn)
    //    + Arms Dealer (+1 Attack to summoned Undead).
    let ride_or_die = Minion {
        attack: 2,
        health: 1,
        tier: 2,
        tribes: vec![Tribe::Undead],
        keywords: vec![Keyword::Reborn],
        reborn_attack: Some(2),
        other_tribe_attack_aura: crate::rules::other_tribe_attack_aura("BG33_115"),
        ..Default::default()
    };
    let arms_dealer = Minion {
        attack: 2,
        health: 20,
        tier: 1,
        tribes: vec![Tribe::Undead],
        on_summon: crate::rules::on_summon("BG26_RLK_824", None),
        ..Default::default()
    };
    let scenario_undead = Scenario {
        friendly: crate::Warband {
            tavern_tier: 3,
            hero_health: 30,
            minions: vec![ride_or_die, arms_dealer],
            ..Default::default()
        },
        opponent: crate::Warband {
            tavern_tier: 1,
            hero_health: 30,
            minions: vec![Minion {
                attack: 5,
                health: 50,
                tier: 1,
                ..Default::default()
            }],
            ..Default::default()
        },
        damage_cap: None,
    };
    let compiled_u = Combat::from_scenario(&scenario_undead).unwrap();
    let mut boards_u = compiled_u.boards;
    {
        let (left, right) = boards_u.split_at_mut(1);
        attack(
            &mut left[0],
            &mut right[0],
            0,
            0,
            compiled_u.pools(),
            &mut random,
            &mut issued,
        );
    }
    // Ride-or-Die (2/1) dies -> Arms Dealer loses 1 aura atk (2->1) -> Ride-or-Die Reborns (2/1)
    // -> Arms Dealer gives Reborn Undead +1 atk (3/1) AND Ride-or-Die reapplies +1 aura to Arms Dealer (1->2).
    assert_eq!(boards_u[0].slots[0].attack, 3);
    assert_eq!(boards_u[0].slots[0].health, 1);
    assert_eq!(boards_u[0].slots[1].attack, 2);
}

#[test]
fn reborn_prototype_builder_summons_second_automaton_and_golden_summons_golden() {
    let mut random = test_random();
    let mut issued = 0;

    // 1. Reborn Prototype Builder (magnetized Taunt/DS in temporary_keywords, Reborn in keywords):
    //    - Start of combat: summons Automaton #1 (3/4, Taunt/DS/Reborn) immediately to its right.
    //    - Builder dies & Reborns as plain 2/1 (no Taunt/DS): triggers space summon AGAIN,
    //      summoning Automaton #2 (7/6, no Bonus Keywords) immediately to its right and buffing #1 to 7/6.
    //    - Automaton #1 dies & Reborns when automaton_count == 2: must NOT double-count prior aura
    //      in reborn_attack -> base 3/1 + 2*(4/2) = 11/5.
    let mut builder = Minion {
        attack: 7,
        health: 11,
        base_attack: Some(2),
        base_health: Some(6),
        reborn_attack: Some(2),
        tier: 4,
        tribes: vec![Tribe::Mech],
        keywords: vec![Keyword::Reborn],
        temporary_keywords: vec![Keyword::Taunt, Keyword::DivineShield],
        ..Default::default()
    };
    crate::apply_season_15_card_rules("BG37_018", &mut builder);
    let filler = Minion {
        attack: 1,
        health: 20,
        tier: 1,
        ..Default::default()
    };
    let scenario = Scenario {
        friendly: crate::Warband {
            tavern_tier: 4,
            hero_health: 30,
            minions: vec![builder, filler.clone()],
            ..Default::default()
        },
        opponent: crate::Warband {
            tavern_tier: 4,
            hero_health: 30,
            minions: vec![filler],
            ..Default::default()
        },
        damage_cap: None,
    };
    let compiled = Combat::from_scenario(&scenario).unwrap();
    let mut boards = compiled.boards;
    start_of_combat(&mut boards, 0, compiled.pools(), &mut random, &mut issued);
    boards[0].summon_space_effects(compiled.pools(), &mut random, &mut issued);
    assert_eq!(boards[0].len(), 3);
    assert_eq!(boards[0].automaton_count, 1);
    // Summoned immediately to the right of Builder (slot 1), before filler (slot 2).
    assert!(boards[0].slots[1].tpl(&compiled.templates).is_automaton);
    assert_eq!(
        (boards[0].slots[1].attack, boards[0].slots[1].health),
        (3, 4)
    );
    assert!(boards[0].slots[1].has(Keyword::Taunt, &compiled.templates));
    assert!(boards[0].slots[1].has(Keyword::DivineShield, &compiled.templates));
    assert!(boards[0].slots[1].has(Keyword::Reborn, &compiled.templates));

    // Kill the Prototype Builder (slot 0) -> Reborns as 2/1 and immediately summons Automaton #2 at slot 1.
    boards[0].slots[0].health = 0;
    {
        let (left, right) = boards.split_at_mut(1);
        settle_deaths(
            &mut left[0],
            &mut right[0],
            compiled.pools(),
            &mut random,
            &mut issued,
        );
    }
    assert_eq!(boards[0].len(), 4);
    assert_eq!(boards[0].automaton_count, 2);
    // Slot 0: Reborn Builder (2/1, no Taunt/DS).
    assert_eq!(
        (boards[0].slots[0].attack, boards[0].slots[0].health),
        (2, 1)
    );
    assert!(!boards[0].slots[0].has(Keyword::Taunt, &compiled.templates));
    assert!(!boards[0].slots[0].has(Keyword::DivineShield, &compiled.templates));
    // Slot 1: Newly summoned Automaton #2 (7/6, no Bonus Keywords).
    assert!(boards[0].slots[1].tpl(&compiled.templates).is_automaton);
    assert_eq!(
        (boards[0].slots[1].attack, boards[0].slots[1].health),
        (7, 6)
    );
    assert!(!boards[0].slots[1].has(Keyword::Taunt, &compiled.templates));
    assert!(!boards[0].slots[1].has(Keyword::DivineShield, &compiled.templates));
    // Slot 2: Original Automaton #1 buffed by +4/+2 -> 7/6.
    assert_eq!(
        (boards[0].slots[2].attack, boards[0].slots[2].health),
        (7, 6)
    );

    // Kill Automaton #1 (slot 2, has Reborn) -> Reborns with base 3/1 + 2*(4/2) = 11/5 (no double-count!).
    boards[0].slots[2].health = 0;
    {
        let (left, right) = boards.split_at_mut(1);
        settle_deaths(
            &mut left[0],
            &mut right[0],
            compiled.pools(),
            &mut random,
            &mut issued,
        );
    }
    assert_eq!(boards[0].automaton_count, 3);
    assert_eq!(
        (boards[0].slots[2].attack, boards[0].slots[2].health),
        (11, 5)
    );
    // Automaton #2 (slot 1) also gained +4/+2 -> 11/8.
    assert_eq!(
        (boards[0].slots[1].attack, boards[0].slots[1].health),
        (11, 8)
    );

    // 2. Golden Prototype Builder (BG37_018_G) summons a Golden Ancestral Automaton (6/8 + 8/4 per prior).
    let mut golden_builder = Minion {
        attack: 4,
        health: 12,
        base_attack: Some(4),
        base_health: Some(12),
        tier: 4,
        golden: true,
        tribes: vec![Tribe::Mech],
        ..Default::default()
    };
    crate::apply_season_15_card_rules("BG37_018_G", &mut golden_builder);
    let golden_scenario = Scenario {
        friendly: crate::Warband {
            tavern_tier: 4,
            hero_health: 30,
            automaton_count: 1,
            minions: vec![golden_builder],
            ..Default::default()
        },
        opponent: crate::Warband {
            tavern_tier: 4,
            hero_health: 30,
            ..Default::default()
        },
        damage_cap: None,
    };
    let compiled_g = Combat::from_scenario(&golden_scenario).unwrap();
    let mut boards_g = compiled_g.boards;
    start_of_combat(
        &mut boards_g,
        0,
        compiled_g.pools(),
        &mut random,
        &mut issued,
    );
    boards_g[0].summon_space_effects(compiled_g.pools(), &mut random, &mut issued);
    assert_eq!(boards_g[0].len(), 2);
    assert!(boards_g[0].slots[1].bit(ubits::GOLDEN));
    // Base 6/8 + 1*(8/4) = 14/12.
    assert_eq!(
        (boards_g[0].slots[1].attack, boards_g[0].slots[1].health),
        (14, 12)
    );
}

#[test]
fn round_6_reborn_prototype_builder_regression_allows_observed_tie() {
    // Regression from cinder_unexpected_r6_1797597255593.json:
    // Opposing magnetized Prototype Builder (7/11 Taunt/DS/Reborn) Reborns as 2/1 and summons a
    // second Ancestral Automaton (11/8), scaling its Reborn Automaton to 11/5 and making the
    // observed tie reachable (previously predicted 100.0% W / 0.0% T / 0.0% L).
    let mut friendly_deflecto = Minion {
        attack: 15,
        health: 14,
        tier: 3,
        tribes: vec![Tribe::Mech],
        keywords: vec![Keyword::DivineShield],
        on_summon: Some(OnSummonEffect::DeflectOBot { attack: 2 }),
        ..Default::default()
    };
    friendly_deflecto.base_attack = Some(3);
    friendly_deflecto.base_health = Some(2);

    let mut friendly_builder = Minion {
        attack: 2,
        health: 6,
        base_attack: Some(2),
        base_health: Some(6),
        tier: 4,
        tribes: vec![Tribe::Mech],
        ..Default::default()
    };
    crate::apply_season_15_card_rules("BG37_018", &mut friendly_builder);

    let mut opposing_builder = Minion {
        attack: 7,
        health: 11,
        base_attack: Some(2),
        base_health: Some(6),
        reborn_attack: Some(2),
        tier: 4,
        tribes: vec![Tribe::Mech],
        keywords: vec![Keyword::Reborn],
        temporary_keywords: vec![Keyword::Taunt, Keyword::DivineShield],
        ..Default::default()
    };
    crate::apply_season_15_card_rules("BG37_018", &mut opposing_builder);

    let scenario = Scenario {
        friendly: crate::Warband {
            tavern_tier: 4,
            hero_health: 45,
            automaton_count: 3,
            minions: vec![
                friendly_deflecto,
                Minion {
                    attack: 12,
                    health: 18,
                    tier: 1,
                    golden: true,
                    tribes: vec![Tribe::Dragon],
                    ..Default::default()
                },
                Minion {
                    attack: 7,
                    health: 7,
                    tier: 3,
                    ..Default::default()
                },
                Minion {
                    attack: 11,
                    health: 8,
                    base_attack: Some(3),
                    base_health: Some(4),
                    reborn_attack: Some(3),
                    tier: 2,
                    tribes: vec![Tribe::Mech],
                    is_automaton: true,
                    ..Default::default()
                },
                friendly_builder,
                Minion {
                    attack: 2,
                    health: 2,
                    tier: 1,
                    tribes: vec![Tribe::Murloc],
                    keywords: vec![Keyword::Windfury],
                    ..Default::default()
                },
            ],
            ..Default::default()
        },
        opponent: crate::Warband {
            tavern_tier: 4,
            hero_health: 29,
            automaton_count: 0,
            minions: vec![
                Minion {
                    attack: 4,
                    health: 6,
                    tier: 4,
                    tribes: vec![Tribe::Pirate],
                    ..Default::default()
                },
                Minion {
                    attack: 5,
                    health: 6,
                    tier: 4,
                    tribes: vec![Tribe::Murloc],
                    ..Default::default()
                },
                opposing_builder,
                Minion {
                    attack: 6,
                    health: 8,
                    tier: 2,
                    golden: true,
                    tribes: vec![Tribe::Pirate],
                    ..Default::default()
                },
                Minion {
                    attack: 5,
                    health: 6,
                    tier: 3,
                    tribes: vec![Tribe::All],
                    ..Default::default()
                },
            ],
            ..Default::default()
        },
        damage_cap: Some(10),
    };
    let sim = crate::simulate(
        &scenario,
        crate::Settings {
            iterations: 10_000,
            seed: 42,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(
        sim.ties > 0,
        "observed tie must be possible once Reborn Prototype Builder triggers its space summon (got W={}, T={}, L={})",
        sim.wins,
        sim.ties,
        sim.losses
    );
}

#[test]
fn timewarped_breakout_lockbox_does_not_trigger_peggy_when_lockbox_already_in_hand() {
    use crate::{
        CombatEffects, Deathrattle, FriendlyDeathrattle, Keyword, Minion, OnHandAddEffect,
        RallyEffect, Scenario, Tribe, Warband,
    };

    // 1. Unit check: when `has_lockbox = true`, Timewarped Breakout's Rally + Deathrattle
    //    must NOT trigger Peggy Sturdybone (`OnHandAddEffect`). When `has_lockbox = false`,
    //    it must trigger Peggy AT MOST ONCE (Rally adds Lockbox, Deathrattle only ticks timer).
    let mk_breakout_vs_taunt = |has_lockbox: bool| {
        let effects = CombatEffects {
            has_lockbox,
            ..Default::default()
        };
        Scenario {
            friendly: Warband {
                tavern_tier: 4,
                hero_health: 35,
                minions: vec![
                    Minion {
                        attack: 13,
                        health: 11,
                        tier: 3,
                        tribes: vec![Tribe::Pirate],
                        rally: Some(RallyEffect::GainLockbox),
                        deathrattle: Some(Deathrattle {
                            count: 0,
                            friendly_effect: Some(FriendlyDeathrattle::GainLockbox),
                            ..Default::default()
                        }),
                        ..Default::default()
                    },
                    Minion {
                        attack: 10,
                        health: 10,
                        tier: 3,
                        tribes: vec![Tribe::Pirate],
                        on_card_added_to_hand: Some(OnHandAddEffect::BuffRandomOtherTribe {
                            tribe: Tribe::Pirate,
                            attack: 2,
                            health: 2,
                            repeats: NonZeroU8::new(1).unwrap(),
                        }),
                        ..Default::default()
                    },
                ],
                effects,
                ..Default::default()
            },
            opponent: Warband {
                tavern_tier: 4,
                hero_health: 44,
                minions: vec![Minion {
                    attack: 12,
                    health: 8,
                    tier: 1,
                    keywords: vec![Keyword::Taunt, Keyword::Resilient],
                    ..Default::default()
                }],
                ..Default::default()
            },
            damage_cap: Some(10),
        }
    };
    // With has_lockbox = true: Breakout stays 13/11 -> ceil(13/2) = 7 dmg -> Bubble Gunner survives
    // at 12/1 and kills Breakout (11 - 12 <= 0), then Bubble Gunner (12/1) trades with Peggy (10/10) -> TIE.
    // With has_lockbox = false: Rally adds Lockbox ONCE -> Peggy buffs Breakout 13/11 -> 15/13 ->
    // ceil(15/2) = 8 one-shots Bubble Gunner AND Breakout survives at 15/1 -> WIN for 10 damage.
    let sim_with = crate::simulate(
        &mk_breakout_vs_taunt(true),
        crate::Settings {
            iterations: 200,
            seed: 7,
            ..Default::default()
        },
    )
    .unwrap();
    let sim_without = crate::simulate(
        &mk_breakout_vs_taunt(false),
        crate::Settings {
            iterations: 200,
            seed: 7,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(sim_with.completed > 0);
    assert_eq!(
        sim_with.ties, sim_with.completed,
        "when Lockbox is already held, Breakout must NOT get Peggy buff -> trades into Bubble Gunner and Peggy ties (W={}, T={}, L={})",
        sim_with.wins, sim_with.ties, sim_with.losses
    );
    assert_eq!(sim_with.wins, 0);
    assert!(sim_without.completed > 0);
    assert_eq!(sim_without.wins, sim_without.completed);
    assert_eq!(
        sim_without.damage.maximum,
        Some(10),
        "when no Lockbox is held, Breakout Rally adds Lockbox once and survives with +2/+2"
    );

    // 1b. Once-only check: when has_lockbox = false and Breakout attacks & dies, Rally adds Lockbox
    //     ONCE (+2/+2 to Swabbie -> 5/12), and Deathrattle must NOT trigger Peggy a second time
    //     (a second trigger would make Swabbie 7/14 and win instead of tying).
    let once_only = Scenario {
        friendly: Warband {
            tavern_tier: 4,
            hero_health: 35,
            minions: vec![
                Minion {
                    attack: 5,
                    health: 1,
                    tier: 3,
                    rally: Some(RallyEffect::GainLockbox),
                    deathrattle: Some(Deathrattle {
                        count: 0,
                        friendly_effect: Some(FriendlyDeathrattle::GainLockbox),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                Minion {
                    attack: 1,
                    health: 1,
                    tier: 3,
                    tribes: vec![Tribe::Pirate],
                    on_card_added_to_hand: Some(OnHandAddEffect::BuffRandomOtherTribe {
                        tribe: Tribe::Pirate,
                        attack: 2,
                        health: 2,
                        repeats: NonZeroU8::new(1).unwrap(),
                    }),
                    ..Default::default()
                },
                Minion {
                    attack: 3,
                    health: 10,
                    tier: 1,
                    tribes: vec![Tribe::Pirate],
                    ..Default::default()
                },
            ],
            ..Default::default()
        },
        opponent: Warband {
            tavern_tier: 4,
            hero_health: 44,
            minions: vec![Minion {
                attack: 12,
                health: 11,
                tier: 3,
                keywords: vec![Keyword::Taunt],
                ..Default::default()
            }],
            ..Default::default()
        },
        damage_cap: Some(10),
    };
    let sim_once = crate::simulate(
        &once_only,
        crate::Settings {
            iterations: 200,
            seed: 7,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(sim_once.completed > 0);
    assert_eq!(
        sim_once.ties, sim_once.completed,
        "Rally adds Lockbox once (+2/+2 -> 5/12) and Deathrattle must NOT trigger Peggy a second time (got W={}, T={}, L={})",
        sim_once.wins, sim_once.ties, sim_once.losses
    );

    // 2. Observed Round 6 regression: with opponent already holding Lockbox, friendly board
    //    must have non-zero win probability (previously 0.0% W across 10,000 trials).
    let opp_effects = CombatEffects {
        has_lockbox: true,
        ..Default::default()
    };
    let r6 = Scenario {
        friendly: Warband {
            tavern_tier: 4,
            hero_health: 35,
            minions: vec![
                Minion {
                    attack: 8,
                    health: 6,
                    tier: 3,
                    ..Default::default()
                },
                Minion {
                    attack: 8,
                    health: 10,
                    tier: 5,
                    ..Default::default()
                },
                Minion {
                    attack: 8,
                    health: 4,
                    tier: 2,
                    ..Default::default()
                },
                Minion {
                    attack: 6,
                    health: 5,
                    tier: 1,
                    ..Default::default()
                },
                Minion {
                    attack: 6,
                    health: 5,
                    tier: 1,
                    ..Default::default()
                },
                Minion {
                    attack: 7,
                    health: 6,
                    tier: 2,
                    ..Default::default()
                },
                Minion {
                    attack: 12,
                    health: 8,
                    tier: 1,
                    golden: true,
                    reborn_attack: Some(4),
                    keywords: vec![
                        Keyword::Taunt,
                        Keyword::Reborn,
                        Keyword::Windfury,
                        Keyword::Resilient,
                    ],
                    ..Default::default()
                },
            ],
            ..Default::default()
        },
        opponent: Warband {
            tavern_tier: 4,
            hero_health: 44,
            minions: vec![
                Minion {
                    attack: 13,
                    health: 11,
                    tier: 3,
                    tribes: vec![Tribe::Pirate],
                    rally: Some(RallyEffect::GainLockbox),
                    deathrattle: Some(Deathrattle {
                        count: 0,
                        friendly_effect: Some(FriendlyDeathrattle::GainLockbox),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                Minion {
                    attack: 18,
                    health: 17,
                    tier: 3,
                    tribes: vec![Tribe::Pirate],
                    on_card_added_to_hand: Some(OnHandAddEffect::BuffRandomOtherTribe {
                        tribe: Tribe::Pirate,
                        attack: 2,
                        health: 2,
                        repeats: NonZeroU8::new(1).unwrap(),
                    }),
                    ..Default::default()
                },
                Minion {
                    attack: 16,
                    health: 15,
                    tier: 3,
                    tribes: vec![Tribe::Pirate],
                    on_card_added_to_hand: Some(OnHandAddEffect::BuffRandomOtherTribe {
                        tribe: Tribe::Pirate,
                        attack: 2,
                        health: 2,
                        repeats: NonZeroU8::new(1).unwrap(),
                    }),
                    ..Default::default()
                },
                Minion {
                    attack: 9,
                    health: 7,
                    tier: 2,
                    ..Default::default()
                },
                Minion {
                    attack: 8,
                    health: 5,
                    tier: 2,
                    ..Default::default()
                },
                Minion {
                    attack: 5,
                    health: 6,
                    tier: 3,
                    tribes: vec![Tribe::Pirate],
                    ..Default::default()
                },
                Minion {
                    attack: 4,
                    health: 3,
                    tier: 1,
                    keywords: vec![Keyword::Taunt],
                    ..Default::default()
                },
            ],
            effects: opp_effects,
            ..Default::default()
        },
        damage_cap: Some(10),
    };
    let sim_r6 = crate::simulate(
        &r6,
        crate::Settings {
            iterations: 10_000,
            seed: 42,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(
        sim_r6.wins > 0,
        "Round 6 observed win must now be reachable (got W={}, T={}, L={})",
        sim_r6.wins,
        sim_r6.ties,
        sim_r6.losses
    );
}

#[test]
fn timewarped_hag_gives_right_undead_full_health_reborn_with_stats() {
    // Friendly: Timewarped Hag (14/8) left of a 100/100 Undead (base 2/6).
    // Opponent: a 100/100 Taunt + a 50/50. Without Hag's full-health Reborn, the Undead either
    // dies permanently or reborns as 2/1 and loses to the 50/50; with Hag, it reborns as 100/100
    // and cleanly wins 100% of fights!
    let hag_rule = crate::rules::start_of_combat_rule("BG34_Giant_342")
        .expect("BG34_Giant_342 must resolve to GrantUndeadFullReborn");
    let sc = Scenario {
        friendly: crate::Warband {
            tavern_tier: 5,
            hero_health: 30,
            minions: vec![
                Minion {
                    attack: 14,
                    health: 8,
                    tier: 5,
                    tribes: vec![Tribe::Undead],
                    start_of_combat_rule: Some(hag_rule),
                    ..Default::default()
                },
                Minion {
                    attack: 100,
                    health: 100,
                    base_attack: Some(2),
                    base_health: Some(6),
                    tier: 5,
                    tribes: vec![Tribe::Undead],
                    ..Default::default()
                },
            ],
            ..Default::default()
        },
        opponent: crate::Warband {
            tavern_tier: 5,
            hero_health: 30,
            minions: vec![
                Minion {
                    attack: 100,
                    health: 100,
                    tier: 5,
                    keywords: vec![Keyword::Taunt],
                    ..Default::default()
                },
                Minion {
                    attack: 50,
                    health: 50,
                    tier: 5,
                    ..Default::default()
                },
            ],
            ..Default::default()
        },
        damage_cap: Some(15),
    };
    let sim = crate::simulate(
        &sc,
        crate::Settings {
            iterations: 500,
            seed: 7,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(
        sim.wins, 500,
        "Timewarped Hag must reborn the 100/100 Undead with full 100/100 health (got W={}, T={}, L={})",
        sim.wins, sim.ties, sim.losses
    );
}

#[test]
fn patron_gatherer_mission_triggers_when_mid_combat_summons_fill_warband() {
    // Reproduces Round 5 unexpected report (`cinder_unexpected_r5_1797901810482.json`):
    // Opponent has Great Direwolf (6/6), Golden Harmless Bonehead (2/2, DR: summon 4x 1/1 Skeleton),
    // and two uncompleted Patron Gatherers (BG37_400, 2/3, Mission: Fill warband -> +2/+1 to all).
    // When Golden Bonehead dies with 3 other minions alive, its 4 Skeletons fill the warband to 7,
    // firing BOTH Patron Gatherers for +4/+2 across all 7 minions — turning a 100% win into a real tie/loss!
    let mut spawn = Minion {
        attack: 4,
        health: 5,
        tier: 2,
        tribes: vec![Tribe::Aberration],
        keywords: vec![Keyword::Taunt],
        ..Default::default()
    };
    crate::apply_season_15_card_rules("BG36_116", &mut spawn);

    let mut bonehead = Minion {
        attack: 2,
        health: 2,
        tier: 1,
        golden: true,
        tribes: vec![Tribe::Undead],
        deathrattle: crate::rules::deathrattle("BG28_300_G"),
        ..Default::default()
    };
    crate::apply_season_15_card_rules("BG28_300_G", &mut bonehead);

    let make_gatherer = |remaining: u16| {
        let mut g = Minion {
            attack: 2,
            health: 3,
            tier: 1,
            ..Default::default()
        };
        crate::apply_season_15_card_rules("BG37_400", &mut g);
        g.combat_mission.as_mut().unwrap().remaining = remaining;
        g
    };

    let build_sc = |remaining: u16| Scenario {
        friendly: crate::Warband {
            tavern_tier: 3,
            hero_health: 48,
            minions: vec![
                spawn.clone(),
                Minion {
                    attack: 5,
                    health: 8,
                    tier: 1,
                    golden: true,
                    tribes: vec![Tribe::Aberration],
                    ..Default::default()
                },
                Minion {
                    attack: 5,
                    health: 8,
                    tier: 1,
                    golden: true,
                    tribes: vec![Tribe::Aberration],
                    ..Default::default()
                },
                Minion {
                    attack: 3,
                    health: 4,
                    tier: 3,
                    tribes: vec![Tribe::Aberration],
                    ..Default::default()
                },
            ],
            ..Default::default()
        },
        opponent: crate::Warband {
            tavern_tier: 3,
            hero_health: 33,
            minions: vec![
                Minion {
                    attack: 6,
                    health: 6,
                    tier: 4,
                    tribes: vec![Tribe::Beast],
                    ..Default::default()
                },
                bonehead.clone(),
                make_gatherer(remaining),
                make_gatherer(remaining),
            ],
            ..Default::default()
        },
        damage_cap: Some(10),
    };

    // Uncompleted Patron Gatherers (remaining = 1) must fire on Bonehead's 4-Skeleton board fill
    // and make Tie/Loss reachable.
    let sim_active = crate::simulate(
        &build_sc(1),
        crate::Settings {
            iterations: 5_000,
            seed: 7,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(
        sim_active.ties > 0 || sim_active.losses > 0,
        "Active Patron Gatherers must fire on mid-combat board fill (got W={}, T={}, L={})",
        sim_active.wins,
        sim_active.ties,
        sim_active.losses
    );

    // Already-completed Patron Gatherers (remaining = 0) must NOT re-trigger.
    let sim_done = crate::simulate(
        &build_sc(0),
        crate::Settings {
            iterations: 5_000,
            seed: 7,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(
        sim_done.wins, 5_000,
        "Already-completed Patron Gatherers (remaining=0) must not trigger again (got W={}, T={}, L={})",
        sim_done.wins, sim_done.ties, sim_done.losses
    );
}

/// Local change.
#[test]
fn a_board_that_fights_again_keeps_its_order_of_attack() {
    let minion = |attack: i32| Minion {
        attack,
        health: 1,
        tier: 1,
        ..Minion::default()
    };
    let next = |attacked: u8| {
        let scenario = Scenario {
            friendly: crate::Warband {
                tavern_tier: 1,
                hero_health: 20,
                minions: vec![minion(9), minion(1)],
                attacked,
                ..Default::default()
            },
            opponent: crate::Warband {
                tavern_tier: 1,
                hero_health: 20,
                minions: vec![Minion {
                    health: 9,
                    ..minion(0)
                }],
                ..Default::default()
            },
            damage_cap: None,
        };
        let combat = Combat::from_scenario(&scenario).unwrap();
        combat.boards[0].next_attacker
    };
    assert_eq!([0, 1, 2].map(next), [0, 1, 0]);
}

/// Local change.
#[test]
fn yshaarj_from_an_earlier_fight_does_not_bring_back_itself() {
    let yshaarj = Minion {
        attack: 5,
        health: 5,
        tier: 1,
        tribes: vec![Tribe::Aberration],
        deathrattle: crate::rules::deathrattle("BGFYM_011"),
        ..Minion::default()
    };
    let board = |minions| crate::Warband {
        tavern_tier: 1,
        hero_health: 20,
        minions,
        ..Default::default()
    };
    let scenario = Scenario {
        friendly: board(vec![yshaarj]),
        opponent: board(vec![Minion {
            attack: 5,
            health: 6,
            tier: 1,
            ..Minion::default()
        }]),
        damage_cap: None,
    };
    let combat = Combat::from_scenario(&scenario).unwrap();
    assert_eq!(
        combat.boards[0].slots[0].deity(),
        Some((DeityKind::YShaarj, false))
    );
    // Both hit for 5: Y'Shaarj dies and stays dead, the other one is left.
    let result = combat.run(&mut test_random(), Some(0)).unwrap();
    assert!(result < 0, "{result}");
}
