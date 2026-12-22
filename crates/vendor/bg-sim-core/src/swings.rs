//! Opt-in combat outcome attribution ("Key Swings").
//!
//! Runs a lightweight, zero-allocation telemetry pass over Monte Carlo trials
//! to identify the 3–4 RNG forks (opening coin flip, scam trading with a big
//! carry, Divine Shield preservation, carry free kills / multi-kills, true
//! value trades vs. bumping into a carry, backline engine survival, cleave
//! positioning) that explain the largest share of outcome variance.

use anyhow::Result;

use crate::{
    Keyword, MAX_BOARD_SIZE, Minion, RallyEffect, Scenario, StartMode, TrialRandom, fight,
};

/// A concrete, board-anchored RNG fork that shifts win probability.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SwingKind {
    /// Equal-size board opening coin flip.
    /// `friendly_first == true` means going first improves your odds;
    /// `friendly_first == false` means going second improves your odds.
    FirstAttacker { friendly_first: bool },
    /// An opponent carry attacked into and was killed/neutralized by your scam unit.
    EnemyIntoScam { enemy_slot: u8, friendly_slot: u8 },
    /// Your scam unit attacked into and killed/neutralized an opponent carry.
    ScamIntoEnemy { friendly_slot: u8, enemy_slot: u8 },
    /// Your non-Divine-Shield unit killed its target and survived its opening attack.
    ValueTrade { friendly_slot: u8 },
    /// Your Divine-Shield unit finished off a target on its opening attack and survived.
    OpeningKill { friendly_slot: u8 },
    /// Your Divine-Shield unit kept its shield intact until it got to attack.
    KeptDivineShield { friendly_slot: u8 },
    /// Your carry killed a top opponent carry for free with Divine Shield (0 HP lost).
    CarryFreeKill { friendly_slot: u8, enemy_slot: u8 },
    /// Your top carry cleared at least `min_kills` enemy minions before dying.
    CarryMultiKill { friendly_slot: u8, min_kills: u8 },
    /// Your unit avoided hitting a top opponent carry on its opening attack.
    AvoidedBigEnemy { friendly_slot: u8, enemy_slot: u8 },
    /// Your fragile backline engine survived the opponent's opening 2 attacks.
    BacklineSurvived { friendly_slot: u8 },
    /// Opponent's fragile backline engine died during your opening 2 attacks.
    EnemyBacklineSniped { enemy_slot: u8 },
    /// Your Cleave minion hit 3 targets (interior defender) on its first attack.
    CleaveThreeTargets { friendly_slot: u8 },
    /// Opponent's Cleave minion hit an edge (<= 2 targets) on its first attack.
    EnemyCleaveEdge { enemy_slot: u8 },
}

/// One ranked swing factor with conditional win rates and reproducible sample trials.
#[derive(Debug, Clone, PartialEq)]
pub struct KeySwingFactor {
    pub kind: SwingKind,
    /// Conditional win-score (`win + 0.5 * tie`, in `0.0..=100.0`) when the event occurred.
    pub win_score_when_true: f32,
    /// Conditional win-score (`win + 0.5 * tie`, in `0.0..=100.0`) when the event did not occur.
    pub win_score_when_false: f32,
    /// Actual win-only rate (`0.0..=100.0`) when the event occurred.
    pub win_pct_when_true: f32,
    /// Actual win-only rate (`0.0..=100.0`) when the event did not occur.
    pub win_pct_when_false: f32,
    /// Positive win-score swing (`win_score_when_true - win_score_when_false`).
    pub delta_pct: f32,
    /// Fraction of trials where the event occurred (`0.0..=100.0`).
    pub frequency_pct: f32,
    /// Variance-explained ranking score: `delta_pct * sqrt(p * (1 - p))`.
    pub importance: f32,
    /// Representative trial index (for `KeySwingsReport::seed`) where the event occurred.
    pub sample_true_trial: Option<u32>,
    /// Representative trial index (for `KeySwingsReport::seed`) where the event did not occur.
    pub sample_false_trial: Option<u32>,
}

/// Ranked outcome-attribution summary for a single combat scenario.
#[derive(Debug, Clone, PartialEq)]
pub struct KeySwingsReport {
    pub seed: u64,
    pub iterations: u32,
    pub baseline_win_pct: f32,
    pub baseline_tie_pct: f32,
    pub factors: Vec<KeySwingFactor>,
}

/// Zero-allocation per-trial telemetry recorded when `FightObserver::Swings` is active.
#[derive(Clone, Copy)]
pub(crate) struct SwingTrial {
    init_serials: [[u16; MAX_BOARD_SIZE]; 2],
    init_lens: [u8; 2],
    pub(crate) equal_board_coin_flip: bool,
    pub(crate) friendly_first: bool,
    side_attacks: [u8; 2],
    friendly_first_atk_seen: u8,
    friendly_opening_kill: u8,
    friendly_kept_ds_to_attack: u8,
    friendly_first_target: [u8; MAX_BOARD_SIZE],
    friendly_died_first_atk: u8,
    friendly_kills: [u8; MAX_BOARD_SIZE],
    friendly_shielded_kill_enemy: [u8; MAX_BOARD_SIZE],
    enemy_attacked_into_scam: [u8; MAX_BOARD_SIZE],
    friendly_scam_hit_enemy: [u8; MAX_BOARD_SIZE],
    died_early: [u8; 2],
    cleave_seen: [u8; 2],
    cleave_hit_three: [u8; 2],
}

impl SwingTrial {
    pub(crate) fn new(init_serials: [[u16; MAX_BOARD_SIZE]; 2], init_lens: [u8; 2]) -> Self {
        Self {
            init_serials,
            init_lens,
            equal_board_coin_flip: false,
            friendly_first: true,
            side_attacks: [0, 0],
            friendly_first_atk_seen: 0,
            friendly_opening_kill: 0,
            friendly_kept_ds_to_attack: 0,
            friendly_first_target: [0xFF; MAX_BOARD_SIZE],
            friendly_died_first_atk: 0,
            friendly_kills: [0; MAX_BOARD_SIZE],
            friendly_shielded_kill_enemy: [0; MAX_BOARD_SIZE],
            enemy_attacked_into_scam: [0; MAX_BOARD_SIZE],
            friendly_scam_hit_enemy: [0; MAX_BOARD_SIZE],
            died_early: [0, 0],
            cleave_seen: [0, 0],
            cleave_hit_three: [0, 0],
        }
    }

    #[inline]
    fn slot_of(&self, side: usize, serial: u16) -> Option<usize> {
        let len = usize::from(self.init_lens[side]).min(MAX_BOARD_SIZE);
        (0..len).find(|&idx| self.init_serials[side][idx] == serial)
    }

    #[inline]
    pub(crate) fn record_first_attacker(&mut self, side: usize, equal_boards: bool) {
        self.friendly_first = side == 0;
        self.equal_board_coin_flip = equal_boards;
    }

    #[allow(clippy::too_many_arguments)]
    #[inline]
    pub(crate) fn record_attack_outcome(
        &mut self,
        att_side: usize,
        def_side: usize,
        att_serial: u16,
        def_serial: u16,
        att_dead: bool,
        def_dead: bool,
        att_had_shield: bool,
        def_had_shield: bool,
        def_neutered: bool,
        att_neutered: bool,
        att_had_cleave: bool,
        cleave_hit_three: bool,
    ) {
        self.side_attacks[att_side] = self.side_attacks[att_side].saturating_add(1);
        let att_slot = self.slot_of(att_side, att_serial);
        let def_slot = self.slot_of(def_side, def_serial);

        if att_side == 0
            && let Some(f) = att_slot
        {
            let bit = 1_u8 << f;
            if (self.friendly_first_atk_seen & bit) == 0 {
                self.friendly_first_atk_seen |= bit;
                self.friendly_first_target[f] = def_slot.map_or(0xFF, |e| e as u8);
                if att_had_shield {
                    self.friendly_kept_ds_to_attack |= bit;
                }
                if att_dead {
                    self.friendly_died_first_atk |= bit;
                } else if def_dead {
                    self.friendly_opening_kill |= bit;
                }
            }
            if def_dead {
                self.friendly_kills[f] = self.friendly_kills[f].saturating_add(1);
            }
            if let Some(e) = def_slot {
                if def_dead || def_neutered {
                    self.friendly_scam_hit_enemy[f] |= 1_u8 << e;
                }
                if def_dead && att_had_shield && !att_dead {
                    self.friendly_shielded_kill_enemy[f] |= 1_u8 << e;
                }
            }
        } else if att_side == 1
            && let Some(f) = def_slot
        {
            if att_dead {
                self.friendly_kills[f] = self.friendly_kills[f].saturating_add(1);
            }
            if let Some(e) = att_slot {
                if att_dead || att_neutered {
                    self.enemy_attacked_into_scam[e] |= 1_u8 << f;
                }
                if att_dead && def_had_shield && !def_dead {
                    self.friendly_shielded_kill_enemy[f] |= 1_u8 << e;
                }
            }
        }

        if att_had_cleave && let Some(s) = att_slot {
            let bit = 1_u8 << s;
            if (self.cleave_seen[att_side] & bit) == 0 {
                self.cleave_seen[att_side] |= bit;
                if cleave_hit_three {
                    self.cleave_hit_three[att_side] |= bit;
                }
            }
        }
    }

    #[inline]
    pub(crate) fn record_post_deaths(
        &mut self,
        friendly_alive_serials: &[u16],
        opponent_alive_serials: &[u16],
    ) {
        if self.side_attacks[1] <= 2 {
            let len = usize::from(self.init_lens[0]).min(MAX_BOARD_SIZE);
            for f in 0..len {
                let s = self.init_serials[0][f];
                if !friendly_alive_serials.contains(&s) {
                    self.died_early[0] |= 1_u8 << f;
                }
            }
        }
        if self.side_attacks[0] <= 2 {
            let len = usize::from(self.init_lens[1]).min(MAX_BOARD_SIZE);
            for e in 0..len {
                let s = self.init_serials[1][e];
                if !opponent_alive_serials.contains(&s) {
                    self.died_early[1] |= 1_u8 << e;
                }
            }
        }
    }
}

fn minion_stat_total(m: &Minion) -> i32 {
    m.attack.max(0).saturating_add(m.health.max(0))
}

fn has_keyword(m: &Minion, kw: Keyword) -> bool {
    m.keywords.contains(&kw) || m.temporary_keywords.contains(&kw)
}

fn is_scam_minion(m: &Minion) -> bool {
    has_keyword(m, Keyword::Venomous)
        || has_keyword(m, Keyword::Poisonous)
        || m.deathrattle.as_ref().is_some_and(|dr| dr.destroy_killer)
        || m.extra_deathrattles.iter().any(|dr| dr.destroy_killer)
        || matches!(m.rally, Some(RallyEffect::StripTauntAndReborn))
        || matches!(m.extra_rally, Some(RallyEffect::StripTauntAndReborn))
}

fn is_cleave_minion(m: &Minion) -> bool {
    has_keyword(m, Keyword::Cleave) || m.excess_damage_cleave > 0
}

fn is_backline_engine(m: &Minion, max_board_stat: i32) -> bool {
    if has_keyword(m, Keyword::Taunt) {
        return false;
    }
    let has_engine_hook = m.deathrattle_extra_triggers > 0
        || m.avenge.is_some()
        || m.on_friendly_death.is_some()
        || m.on_summon.is_some()
        || m.on_friendly_attack.is_some()
        || m.on_excess_summon.is_some()
        || m.on_lose_shield.is_some()
        || m.on_reborn.is_some()
        || m.on_friendly_kill.is_some()
        || m.on_ally_stat_gain.is_some()
        || m.on_friendly_taunt_attacked.is_some()
        || m.combat_stat_doubler.is_some();
    if !has_engine_hook {
        return false;
    }
    let stat = minion_stat_total(m);
    let fragile_cap = ((i64::from(max_board_stat) * 45) / 100).max(40);
    i64::from(stat) <= fragile_cap
}

fn select_top_carries(minions: &[Minion]) -> Vec<usize> {
    if minions.len() < 2 {
        return minions
            .first()
            .filter(|m| minion_stat_total(m) >= 16)
            .map(|_| vec![0])
            .unwrap_or_default();
    }
    let mut ranked: Vec<(usize, i32)> = minions
        .iter()
        .enumerate()
        .map(|(i, m)| (i, minion_stat_total(m)))
        .collect();
    ranked.sort_by_key(|b| std::cmp::Reverse(b.1));
    let max_stat = ranked[0].1;
    if max_stat < 16 {
        return Vec::new();
    }
    let mut out = vec![ranked[0].0];
    if let Some(&(second_idx, second_stat)) = ranked.get(1)
        && second_stat >= 16
        && i64::from(second_stat) * 100 >= i64::from(max_stat) * 55
    {
        out.push(second_idx);
    }
    out
}

#[derive(Clone, Copy)]
enum CandidateSpec {
    FirstAttacker,
    EnemyIntoScam { enemy: usize, friendly: usize },
    ScamIntoEnemy { friendly: usize, enemy: usize },
    ValueTrade { friendly: usize },
    OpeningKill { friendly: usize },
    KeptDivineShield { friendly: usize },
    CarryFreeKill { friendly: usize, enemy: usize },
    CarryMultiKill { friendly: usize, min_kills: u8 },
    AvoidedBigEnemy { friendly: usize, enemy: usize },
    BacklineSurvived { friendly: usize },
    EnemyBacklineSniped { enemy: usize },
    CleaveThreeTargets { friendly: usize },
    EnemyCleaveEdge { enemy: usize },
}

impl CandidateSpec {
    #[inline]
    fn eval(self, t: &SwingTrial) -> Option<bool> {
        match self {
            Self::FirstAttacker => t.equal_board_coin_flip.then_some(t.friendly_first),
            Self::EnemyIntoScam { enemy, friendly } => {
                Some((t.enemy_attacked_into_scam[enemy] & (1_u8 << friendly)) != 0)
            }
            Self::ScamIntoEnemy { friendly, enemy } => {
                Some((t.friendly_scam_hit_enemy[friendly] & (1_u8 << enemy)) != 0)
            }
            Self::ValueTrade { friendly } | Self::OpeningKill { friendly } => {
                let bit = 1_u8 << friendly;
                ((t.friendly_first_atk_seen & bit) != 0)
                    .then_some((t.friendly_opening_kill & bit) != 0)
            }
            Self::KeptDivineShield { friendly } => {
                let bit = 1_u8 << friendly;
                Some((t.friendly_kept_ds_to_attack & bit) != 0)
            }
            Self::CarryFreeKill { friendly, enemy } => {
                Some((t.friendly_shielded_kill_enemy[friendly] & (1_u8 << enemy)) != 0)
            }
            Self::CarryMultiKill {
                friendly,
                min_kills,
            } => Some(t.friendly_kills[friendly] >= min_kills),
            Self::AvoidedBigEnemy { friendly, enemy } => {
                let bit = 1_u8 << friendly;
                ((t.friendly_first_atk_seen & bit) != 0).then_some(
                    !(t.friendly_first_target[friendly] == enemy as u8
                        && (t.friendly_died_first_atk & bit) != 0),
                )
            }
            Self::BacklineSurvived { friendly } => {
                Some((t.died_early[0] & (1_u8 << friendly)) == 0)
            }
            Self::EnemyBacklineSniped { enemy } => Some((t.died_early[1] & (1_u8 << enemy)) != 0),
            Self::CleaveThreeTargets { friendly } => {
                let bit = 1_u8 << friendly;
                ((t.cleave_seen[0] & bit) != 0).then_some((t.cleave_hit_three[0] & bit) != 0)
            }
            Self::EnemyCleaveEdge { enemy } => {
                let bit = 1_u8 << enemy;
                ((t.cleave_seen[1] & bit) != 0).then_some((t.cleave_hit_three[1] & bit) == 0)
            }
        }
    }
}

struct CandidateAcc {
    spec: CandidateSpec,
    n_true: u32,
    n_false: u32,
    score_true: f64,
    score_false: f64,
    wins_true: u32,
    wins_false: u32,
    sample_true_win: Option<u32>,
    sample_true_any: Option<u32>,
    sample_false_loss: Option<u32>,
    sample_false_any: Option<u32>,
    sample_true_loss: Option<u32>,
    sample_false_win: Option<u32>,
    bits: [u64; 4],
}

impl CandidateAcc {
    fn new(spec: CandidateSpec) -> Self {
        Self {
            spec,
            n_true: 0,
            n_false: 0,
            score_true: 0.0,
            score_false: 0.0,
            wins_true: 0,
            wins_false: 0,
            sample_true_win: None,
            sample_true_any: None,
            sample_false_loss: None,
            sample_false_any: None,
            sample_true_loss: None,
            sample_false_win: None,
            bits: [0; 4],
        }
    }

    #[inline]
    fn record(&mut self, trial_idx: u32, happened: bool, damage: i16) {
        let win_score = if damage > 0 {
            1.0
        } else if damage == 0 {
            0.5
        } else {
            0.0
        };
        let is_win = damage > 0;
        let is_loss = damage < 0;
        if happened {
            self.n_true += 1;
            self.score_true += win_score;
            if is_win {
                self.wins_true += 1;
                if self.sample_true_win.is_none() {
                    self.sample_true_win = Some(trial_idx);
                }
            } else if is_loss && self.sample_true_loss.is_none() {
                self.sample_true_loss = Some(trial_idx);
            }
            if self.sample_true_any.is_none() {
                self.sample_true_any = Some(trial_idx);
            }
            if (trial_idx as usize) < 256 {
                let word = (trial_idx as usize) / 64;
                let bit = (trial_idx as usize) % 64;
                self.bits[word] |= 1_u64 << bit;
            }
        } else {
            self.n_false += 1;
            self.score_false += win_score;
            if is_win {
                self.wins_false += 1;
                if self.sample_false_win.is_none() {
                    self.sample_false_win = Some(trial_idx);
                }
            } else if is_loss && self.sample_false_loss.is_none() {
                self.sample_false_loss = Some(trial_idx);
            }
            if self.sample_false_any.is_none() {
                self.sample_false_any = Some(trial_idx);
            }
        }
    }
}

fn bitset_agreement(a: &[u64; 4], b: &[u64; 4], sample_n: u32) -> f32 {
    let n = sample_n.min(256);
    if n == 0 {
        return 0.0;
    }
    let mut same = 0_u32;
    for i in 0..4 {
        let lo = (i * 64) as u32;
        if lo >= n {
            break;
        }
        let valid_bits = (n - lo).min(64);
        let mask = if valid_bits == 64 {
            u64::MAX
        } else {
            (1_u64 << valid_bits) - 1
        };
        let xnor = (!(a[i] ^ b[i])) & mask;
        same += xnor.count_ones();
    }
    let agree = same as f32 / n as f32;
    agree.max(1.0 - agree)
}

fn build_candidates(scenario: &Scenario) -> Vec<CandidateAcc> {
    let mut out = Vec::with_capacity(48);
    let friendly = &scenario.friendly.minions;
    let opponent = &scenario.opponent.minions;

    if friendly.len() == opponent.len() && !friendly.is_empty() {
        out.push(CandidateAcc::new(CandidateSpec::FirstAttacker));
    }

    let friendly_carries = select_top_carries(friendly);
    let enemy_carries = select_top_carries(opponent);
    let friendly_max = friendly.iter().map(minion_stat_total).max().unwrap_or(0);
    let enemy_max = opponent.iter().map(minion_stat_total).max().unwrap_or(0);

    for (f_idx, fm) in friendly.iter().enumerate().take(MAX_BOARD_SIZE) {
        let has_ds = has_keyword(fm, Keyword::DivineShield);
        let is_carry = friendly_carries.contains(&f_idx);

        if is_scam_minion(fm) {
            for &e_idx in &enemy_carries {
                out.push(CandidateAcc::new(CandidateSpec::EnemyIntoScam {
                    enemy: e_idx,
                    friendly: f_idx,
                }));
                out.push(CandidateAcc::new(CandidateSpec::ScamIntoEnemy {
                    friendly: f_idx,
                    enemy: e_idx,
                }));
            }
        } else {
            if f_idx < 4 && fm.attack > 0 {
                if has_ds {
                    out.push(CandidateAcc::new(CandidateSpec::OpeningKill {
                        friendly: f_idx,
                    }));
                } else {
                    out.push(CandidateAcc::new(CandidateSpec::ValueTrade {
                        friendly: f_idx,
                    }));
                }
                for &e_idx in &enemy_carries {
                    if !has_ds && opponent[e_idx].attack >= fm.health.max(1) {
                        out.push(CandidateAcc::new(CandidateSpec::AvoidedBigEnemy {
                            friendly: f_idx,
                            enemy: e_idx,
                        }));
                    }
                }
            }
            if has_ds && fm.attack > 0 && (is_carry || !has_keyword(fm, Keyword::Taunt)) {
                out.push(CandidateAcc::new(CandidateSpec::KeptDivineShield {
                    friendly: f_idx,
                }));
            }
            if has_ds && is_carry {
                for &e_idx in &enemy_carries {
                    if fm.attack >= opponent[e_idx].health.max(1) {
                        out.push(CandidateAcc::new(CandidateSpec::CarryFreeKill {
                            friendly: f_idx,
                            enemy: e_idx,
                        }));
                    }
                }
            }
            if is_carry && opponent.len() >= 2 {
                for min_kills in [2_u8, 3, 4] {
                    if usize::from(min_kills) <= opponent.len() {
                        out.push(CandidateAcc::new(CandidateSpec::CarryMultiKill {
                            friendly: f_idx,
                            min_kills,
                        }));
                    }
                }
            }
        }
        if is_backline_engine(fm, friendly_max) {
            out.push(CandidateAcc::new(CandidateSpec::BacklineSurvived {
                friendly: f_idx,
            }));
        }
        if is_cleave_minion(fm) {
            out.push(CandidateAcc::new(CandidateSpec::CleaveThreeTargets {
                friendly: f_idx,
            }));
        }
    }

    for (e_idx, em) in opponent.iter().enumerate().take(MAX_BOARD_SIZE) {
        if is_backline_engine(em, enemy_max) {
            out.push(CandidateAcc::new(CandidateSpec::EnemyBacklineSniped {
                enemy: e_idx,
            }));
        }
        if is_cleave_minion(em) {
            out.push(CandidateAcc::new(CandidateSpec::EnemyCleaveEdge {
                enemy: e_idx,
            }));
        }
    }

    out
}

/// Runs an attributed Monte Carlo pass and returns the top 4 variance-explaining swing factors.
pub fn analyze_key_swings(
    scenario: &Scenario,
    start_mode: StartMode,
    iterations: u32,
    seed: u64,
) -> Result<KeySwingsReport> {
    let iterations = iterations.clamp(100, 4000);
    let initial = fight::Combat::from_scenario_with_mode(scenario, start_mode)?;
    let mut candidates = build_candidates(scenario);

    let mut total_completed = 0_u32;
    let mut total_wins = 0_u32;
    let mut total_ties = 0_u32;

    for trial_idx in 0..iterations {
        let mut random =
            TrialRandom::seeded(seed ^ u64::from(trial_idx).wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let (dmg_opt, trial) = initial.run_with_swings(&mut random, None);
        let Some(dmg) = dmg_opt else {
            continue;
        };
        total_completed += 1;
        if dmg > 0 {
            total_wins += 1;
        } else if dmg == 0 {
            total_ties += 1;
        }
        for acc in &mut candidates {
            if let Some(happened) = acc.spec.eval(&trial) {
                acc.record(trial_idx, happened, dmg);
            }
        }
    }

    let baseline_win_pct = if total_completed > 0 {
        (total_wins as f32 / total_completed as f32) * 100.0
    } else {
        0.0
    };
    let baseline_tie_pct = if total_completed > 0 {
        (total_ties as f32 / total_completed as f32) * 100.0
    } else {
        0.0
    };

    // Score each candidate by variance explained: |delta| * sqrt(p * (1 - p)).
    let mut scored: Vec<(KeySwingFactor, [u64; 4], u32)> = Vec::new();
    for acc in candidates {
        let obs = acc.n_true + acc.n_false;
        if obs < (total_completed / 4).max(20) {
            continue;
        }
        let p = acc.n_true as f64 / obs as f64;
        if !(0.04..=0.96).contains(&p) {
            continue;
        }
        let score_t = (acc.score_true / f64::from(acc.n_true)) * 100.0;
        let score_f = (acc.score_false / f64::from(acc.n_false)) * 100.0;
        let win_t = (f64::from(acc.wins_true) / f64::from(acc.n_true)) * 100.0;
        let win_f = (f64::from(acc.wins_false) / f64::from(acc.n_false)) * 100.0;
        let raw_delta = score_t - score_f;

        let (kind, s_true, s_false, w_true, w_false, delta, freq, sample_t, sample_f, bits) =
            match acc.spec {
                CandidateSpec::FirstAttacker => {
                    if raw_delta >= 0.0 {
                        (
                            SwingKind::FirstAttacker {
                                friendly_first: true,
                            },
                            score_t,
                            score_f,
                            win_t,
                            win_f,
                            raw_delta,
                            p * 100.0,
                            acc.sample_true_win.or(acc.sample_true_any),
                            acc.sample_false_loss.or(acc.sample_false_any),
                            acc.bits,
                        )
                    } else {
                        let flipped_bits = [!acc.bits[0], !acc.bits[1], !acc.bits[2], !acc.bits[3]];
                        (
                            SwingKind::FirstAttacker {
                                friendly_first: false,
                            },
                            score_f,
                            score_t,
                            win_f,
                            win_t,
                            -raw_delta,
                            (1.0 - p) * 100.0,
                            acc.sample_false_win.or(acc.sample_false_any),
                            acc.sample_true_loss.or(acc.sample_true_any),
                            flipped_bits,
                        )
                    }
                }
                spec => {
                    if raw_delta < 3.0 {
                        continue;
                    }
                    let kind = match spec {
                        CandidateSpec::FirstAttacker => unreachable!(),
                        CandidateSpec::EnemyIntoScam { enemy, friendly } => {
                            SwingKind::EnemyIntoScam {
                                enemy_slot: enemy as u8,
                                friendly_slot: friendly as u8,
                            }
                        }
                        CandidateSpec::ScamIntoEnemy { friendly, enemy } => {
                            SwingKind::ScamIntoEnemy {
                                friendly_slot: friendly as u8,
                                enemy_slot: enemy as u8,
                            }
                        }
                        CandidateSpec::ValueTrade { friendly } => SwingKind::ValueTrade {
                            friendly_slot: friendly as u8,
                        },
                        CandidateSpec::OpeningKill { friendly } => SwingKind::OpeningKill {
                            friendly_slot: friendly as u8,
                        },
                        CandidateSpec::KeptDivineShield { friendly } => {
                            SwingKind::KeptDivineShield {
                                friendly_slot: friendly as u8,
                            }
                        }
                        CandidateSpec::CarryFreeKill { friendly, enemy } => {
                            SwingKind::CarryFreeKill {
                                friendly_slot: friendly as u8,
                                enemy_slot: enemy as u8,
                            }
                        }
                        CandidateSpec::CarryMultiKill {
                            friendly,
                            min_kills,
                        } => SwingKind::CarryMultiKill {
                            friendly_slot: friendly as u8,
                            min_kills,
                        },
                        CandidateSpec::AvoidedBigEnemy { friendly, enemy } => {
                            SwingKind::AvoidedBigEnemy {
                                friendly_slot: friendly as u8,
                                enemy_slot: enemy as u8,
                            }
                        }
                        CandidateSpec::BacklineSurvived { friendly } => {
                            SwingKind::BacklineSurvived {
                                friendly_slot: friendly as u8,
                            }
                        }
                        CandidateSpec::EnemyBacklineSniped { enemy } => {
                            SwingKind::EnemyBacklineSniped {
                                enemy_slot: enemy as u8,
                            }
                        }
                        CandidateSpec::CleaveThreeTargets { friendly } => {
                            SwingKind::CleaveThreeTargets {
                                friendly_slot: friendly as u8,
                            }
                        }
                        CandidateSpec::EnemyCleaveEdge { enemy } => SwingKind::EnemyCleaveEdge {
                            enemy_slot: enemy as u8,
                        },
                    };
                    (
                        kind,
                        score_t,
                        score_f,
                        win_t,
                        win_f,
                        raw_delta,
                        p * 100.0,
                        acc.sample_true_win.or(acc.sample_true_any),
                        acc.sample_false_loss.or(acc.sample_false_any),
                        acc.bits,
                    )
                }
            };

        if delta < 3.0 {
            continue;
        }
        let importance = (delta * (p * (1.0 - p)).sqrt()) as f32;
        if importance < 1.25 {
            continue;
        }
        scored.push((
            KeySwingFactor {
                kind,
                win_score_when_true: s_true as f32,
                win_score_when_false: s_false as f32,
                win_pct_when_true: w_true as f32,
                win_pct_when_false: w_false as f32,
                delta_pct: delta as f32,
                frequency_pct: freq as f32,
                importance,
                sample_true_trial: sample_t,
                sample_false_trial: sample_f,
            },
            bits,
            obs,
        ));
    }

    scored.sort_by(|a, b| {
        b.0.importance
            .partial_cmp(&a.0.importance)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| {
                b.0.delta_pct
                    .partial_cmp(&a.0.delta_pct)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
    });

    // Deduplicate overlapping minion pairs, duplicate MultiKill thresholds on the same carry,
    // and highly correlated bitsets; keep top 4.
    let mut selected: Vec<(KeySwingFactor, [u64; 4], u32)> = Vec::with_capacity(4);
    for (factor, bits, obs) in scored {
        if selected.len() >= 4 {
            break;
        }
        let pair_key = |k: SwingKind| -> Option<(u8, u8)> {
            match k {
                SwingKind::EnemyIntoScam {
                    enemy_slot,
                    friendly_slot,
                }
                | SwingKind::ScamIntoEnemy {
                    friendly_slot,
                    enemy_slot,
                }
                | SwingKind::CarryFreeKill {
                    friendly_slot,
                    enemy_slot,
                }
                | SwingKind::AvoidedBigEnemy {
                    friendly_slot,
                    enemy_slot,
                } => Some((friendly_slot, enemy_slot)),
                _ => None,
            }
        };
        let friendly_slot_of = |k: SwingKind| -> Option<u8> {
            match k {
                SwingKind::EnemyIntoScam { friendly_slot, .. }
                | SwingKind::ScamIntoEnemy { friendly_slot, .. }
                | SwingKind::ValueTrade { friendly_slot }
                | SwingKind::OpeningKill { friendly_slot }
                | SwingKind::KeptDivineShield { friendly_slot }
                | SwingKind::CarryFreeKill { friendly_slot, .. }
                | SwingKind::CarryMultiKill { friendly_slot, .. }
                | SwingKind::AvoidedBigEnemy { friendly_slot, .. }
                | SwingKind::BacklineSurvived { friendly_slot }
                | SwingKind::CleaveThreeTargets { friendly_slot } => Some(friendly_slot),
                _ => None,
            }
        };
        let dup_pair = pair_key(factor.kind).is_some_and(|pk| {
            selected
                .iter()
                .any(|(s, _, _)| pair_key(s.kind) == Some(pk))
        });
        if dup_pair {
            continue;
        }
        // Only keep the single highest-variance CarryMultiKill threshold per friendly carry.
        if let SwingKind::CarryMultiKill { friendly_slot, .. } = factor.kind
            && selected.iter().any(|(s, _, _)| {
                matches!(s.kind, SwingKind::CarryMultiKill { friendly_slot: fs, .. } if fs == friendly_slot)
            })
        {
            continue;
        }
        let same_friendly_count = friendly_slot_of(factor.kind).map_or(0, |fs| {
            selected
                .iter()
                .filter(|(s, _, _)| friendly_slot_of(s.kind) == Some(fs))
                .count()
        });
        if same_friendly_count >= 2 {
            continue;
        }
        let too_correlated = selected.iter().any(|(_, prev_bits, prev_obs)| {
            bitset_agreement(&bits, prev_bits, obs.min(*prev_obs)) > 0.88
        });
        if too_correlated {
            continue;
        }
        selected.push((factor, bits, obs));
    }

    Ok(KeySwingsReport {
        seed,
        iterations: total_completed,
        baseline_win_pct,
        baseline_tie_pct,
        factors: selected.into_iter().map(|(f, _, _)| f).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Deathrattle, Scenario, Warband, replay_combat_steps};

    fn plain(attack: i32, health: i32) -> Minion {
        Minion {
            attack,
            health,
            tier: 3,
            ..Minion::default()
        }
    }

    #[test]
    fn equal_board_coin_flip_surfaces_first_attacker_swing() {
        let mut cannon = plain(20, 10);
        cannon.keywords.push(Keyword::ImmuneWhileAttacking);
        let scenario = Scenario {
            friendly: Warband {
                tavern_tier: 4,
                hero_health: 30,
                minions: vec![cannon.clone()],
                ..Warband::default()
            },
            opponent: Warband {
                tavern_tier: 4,
                hero_health: 30,
                minions: vec![cannon],
                ..Warband::default()
            },
            damage_cap: Some(15),
        };
        let report =
            analyze_key_swings(&scenario, StartMode::PreCombat, 400, 42).expect("key swings");
        assert!(
            report.factors.iter().any(|f| matches!(
                f.kind,
                SwingKind::FirstAttacker {
                    friendly_first: true
                }
            )),
            "expected FirstAttacker swing, got {:?}",
            report.factors
        );
        let first = &report.factors[0];
        assert!(first.delta_pct > 90.0);
        let sample = first.sample_true_trial.expect("sample true trial");
        let steps = replay_combat_steps(
            &scenario,
            report.seed,
            sample,
            StartMode::PreCombat,
            &["Glass Cannon".to_owned()],
            &["Enemy Cannon".to_owned()],
        )
        .expect("replay steps");
        assert!(!steps.is_empty());
    }

    #[test]
    fn big_enemy_into_scam_is_attributed_with_positive_swing() {
        let mut venom = plain(1, 1);
        venom.keywords.push(Keyword::Venomous);
        let scenario = Scenario {
            friendly: Warband {
                tavern_tier: 5,
                hero_health: 30,
                minions: vec![plain(15, 15), venom, plain(15, 15)],
                ..Warband::default()
            },
            opponent: Warband {
                tavern_tier: 5,
                hero_health: 30,
                minions: vec![plain(100, 100), plain(6, 6), plain(6, 6)],
                ..Warband::default()
            },
            damage_cap: Some(15),
        };
        let report =
            analyze_key_swings(&scenario, StartMode::PreCombat, 600, 77).expect("key swings");
        assert!(
            report.factors.iter().any(|f| matches!(
                f.kind,
                SwingKind::EnemyIntoScam {
                    enemy_slot: 0,
                    friendly_slot: 1
                } | SwingKind::ScamIntoEnemy {
                    friendly_slot: 1,
                    enemy_slot: 0
                }
            )),
            "expected scam vs carry swing, got {:?}",
            report.factors
        );
    }

    #[test]
    fn backline_titus_survival_is_attributed() {
        let mut dr = plain(10, 10);
        dr.deathrattle = Some(Deathrattle {
            attack: 12,
            health: 12,
            count: 2,
            ..Deathrattle::default()
        });
        let mut titus = plain(1, 7);
        titus.deathrattle_extra_triggers = 1;
        let scenario = Scenario {
            friendly: Warband {
                tavern_tier: 5,
                hero_health: 30,
                minions: vec![plain(10, 10), dr, titus],
                ..Warband::default()
            },
            opponent: Warband {
                tavern_tier: 5,
                hero_health: 30,
                minions: vec![plain(14, 14), plain(14, 14), plain(14, 14)],
                ..Warband::default()
            },
            damage_cap: Some(15),
        };
        let report =
            analyze_key_swings(&scenario, StartMode::PreCombat, 600, 99).expect("key swings");
        assert!(
            report
                .factors
                .iter()
                .any(|f| matches!(f.kind, SwingKind::BacklineSurvived { friendly_slot: 2 })),
            "expected BacklineSurvived for Titus, got {:?}",
            report.factors
        );
    }

    #[test]
    fn value_trade_avoiding_big_enemy_is_attributed() {
        let scenario = Scenario {
            friendly: Warband {
                tavern_tier: 5,
                hero_health: 30,
                minions: vec![plain(20, 20), plain(35, 35)],
                ..Warband::default()
            },
            opponent: Warband {
                tavern_tier: 5,
                hero_health: 30,
                minions: vec![plain(50, 50), plain(15, 15), plain(15, 15)],
                ..Warband::default()
            },
            damage_cap: Some(15),
        };
        let report =
            analyze_key_swings(&scenario, StartMode::PreCombat, 600, 123).expect("key swings");
        assert!(
            report.factors.iter().any(|f| matches!(
                f.kind,
                SwingKind::ValueTrade {
                    friendly_slot: 0 | 1
                } | SwingKind::AvoidedBigEnemy {
                    friendly_slot: 0 | 1,
                    enemy_slot: 0
                }
            )),
            "expected value trade / avoid big enemy swing, got {:?}",
            report.factors
        );
    }

    #[test]
    fn carry_shield_and_free_kill_attributed_on_elemental_vs_dragons_board() {
        // Mirrors Buttons (1.7k/1.8k DS WF + 325/341 DS WF + 2 DS Taunts) vs Marin (six 583-884 Dragons).
        let with_kw = |atk: i32, hp: i32, kws: &[Keyword]| -> Minion {
            let mut m = plain(atk, hp);
            m.keywords.extend_from_slice(kws);
            m
        };
        let scenario = Scenario {
            friendly: Warband {
                tavern_tier: 6,
                hero_health: 13,
                minions: vec![
                    with_kw(192, 265, &[Keyword::Taunt, Keyword::DivineShield]),
                    with_kw(250, 312, &[Keyword::Taunt, Keyword::DivineShield]),
                    with_kw(325, 341, &[Keyword::DivineShield, Keyword::Windfury]),
                    with_kw(1700, 1800, &[Keyword::DivineShield, Keyword::Windfury]),
                    plain(126, 163),
                    plain(56, 96),
                    plain(14, 14),
                ],
                ..Warband::default()
            },
            opponent: Warband {
                tavern_tier: 6,
                hero_health: 16,
                minions: vec![
                    plain(636, 558),
                    plain(884, 811),
                    plain(640, 560),
                    plain(610, 518),
                    plain(583, 478),
                    with_kw(638, 379, &[Keyword::Taunt]),
                ],
                ..Warband::default()
            },
            damage_cap: Some(15),
        };
        let report =
            analyze_key_swings(&scenario, StartMode::PreCombat, 1000, 555).expect("key swings");
        // Must NEVER mislabel a Divine Shield minion as a raw-stat ValueTrade.
        assert!(
            !report.factors.iter().any(|f| matches!(
                f.kind,
                SwingKind::ValueTrade {
                    friendly_slot: 2 | 3
                }
            )),
            "DS minions must not be mislabeled as ValueTrade: {:?}",
            report.factors
        );
        // Must surface the 1.7k/1.8k carry's real decisive factors (multi-kill, free kill, or kept DS).
        assert!(
            report.factors.iter().any(|f| matches!(
                f.kind,
                SwingKind::CarryFreeKill {
                    friendly_slot: 3,
                    ..
                } | SwingKind::CarryMultiKill {
                    friendly_slot: 3,
                    ..
                } | SwingKind::KeptDivineShield {
                    friendly_slot: 3 | 2
                }
            )),
            "expected carry/shield factor on 1.7k/1.8k vs dragons board, got {:?}",
            report.factors
        );
    }
}
