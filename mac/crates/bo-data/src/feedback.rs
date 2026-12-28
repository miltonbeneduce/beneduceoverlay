//! What stood out in a finished match, in plain sentences. Everything comes from the odds of its
//! fights, so every sentence can be checked in the game review.

use crate::{
    cards::Cards,
    odds::{Luck, Odds, percent, simulate_order},
    store::Data,
};
use anyhow::Result;
use bg_card_db::Card;
use bg_sim_core::{PermEval, StartMode, compile_scenario, observed, run_in_live_pool};
use bg_state_engine::Combat;
use bo_core::game::{Fight, FightId};

/// More would not be read.
const SHOWN: usize = 3;
/// How much another order must add to the chance to win, to be worth telling.
const GAIN: f32 = 0.10;
/// How much moving a second minion must add to moving only one.
const SECOND_GAIN: f32 = 0.05;
/// How far the odds that were saved may be from those of today. An older version of the simulator
/// may have made them, and then two different numbers would be shown for the same board.
const AGREES: f32 = 0.04;
/// Fights played out for each order while searching.
const TRIALS: u32 = 1_000;

/// One fight of a finished match.
#[derive(Debug, Clone, PartialEq)]
pub struct Fought {
    pub id: FightId,
    /// The partner's board fought, not the player's.
    pub partner: bool,
    /// 1 if it was won, 0 for a tie and -1 if it was lost.
    pub result: Option<i8>,
    pub odds: Option<Odds>,
}

impl Fought {
    /// Only odds that are not a guess.
    fn sure(&self) -> Option<&Odds> {
        self.odds.as_ref().filter(|odds| odds.unsure.is_empty())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Finding {
    pub title: String,
    pub text: String,
    /// The fight that shows it best.
    pub fight: FightId,
    /// The better order of that fight: old indexes from left to right.
    pub order: Option<Vec<usize>>,
    /// Roughly how many wins it cost.
    cost: f32,
}

/// An order that would have won more often against the same board.
#[derive(Debug, Clone, PartialEq)]
struct Better {
    /// Old indexes from left to right.
    order: Vec<usize>,
    /// Old indexes of the one or two minions to move.
    moved: Vec<usize>,
    before: Odds,
    after: Odds,
}

/// The most important findings first. `None` if no odds are known, and empty if nothing stood out.
/// `load` gives the details of a fight if they were kept. This may take some seconds.
pub fn review(
    fights: &[Fought],
    load: impl Fn(FightId) -> Option<Fight>,
    data: &Data,
) -> Option<Vec<Finding>> {
    fights.iter().find_map(Fought::sure)?;
    let mut orders: Vec<Finding> = fights
        .iter()
        .filter(|fought| could_improve(fought))
        .filter_map(|fought| {
            let fight = load(fought.id)?;
            let better = better_order(&fight.0, &data.sim_cards).unwrap_or_else(|error| {
                eprintln!("cannot try other orders: {error:#}");
                None
            })?;
            let known = agrees(fought.sure()?, &better.before);
            known.then(|| order(fought.id, &fight.0, better, &data.cards))
        })
        .collect();
    orders.sort_by(|a, b| b.cost.total_cmp(&a.cost));
    // Leaves room for something else.
    orders.truncate(SHOWN - 1);
    let luck = luck_of(fights);
    let others = [behind(fights, luck.as_ref()), lucky(fights, luck.as_ref())];
    orders.extend(others.into_iter().flatten());
    orders.sort_by(|a, b| b.cost.total_cmp(&a.cost));
    orders.truncate(SHOWN);
    Some(orders)
}

/// Whether another order could have changed something for the player.
fn could_improve(fought: &Fought) -> bool {
    !fought.partner
        && fought.result.is_some_and(|result| result <= 0)
        && fought.sure().is_some_and(|odds| odds.win + GAIN <= 1.0)
}

fn agrees(saved: &Odds, now: &Odds) -> bool {
    (saved.win - now.win).abs() < AGREES && (saved.tie - now.tie).abs() < AGREES
}

fn luck_of(fights: &[Fought]) -> Option<Luck> {
    let known = fights
        .iter()
        .filter_map(|fought| Some((fought.odds.as_ref()?, fought.result?)));
    Luck::of(known)
}

/// All orders with one minion somewhere else, except those in `moved`.
fn moves(order: &[usize], moved: &[usize]) -> Vec<(usize, Vec<usize>)> {
    let mut found: Vec<(usize, Vec<usize>)> = Vec::new();
    for from in 0..order.len() {
        if moved.contains(&order[from]) {
            continue;
        }
        for to in 0..order.len() {
            let mut next = order.to_vec();
            let minion = next.remove(from);
            next.insert(to, minion);
            if next != order && !found.iter().any(|(_, known)| *known == next) {
                found.push((minion, next));
            }
        }
    }
    found
}

/// Looks for a clearly better order by moving one minion, and a second one only if that helps a
/// lot more. `None` if there is none.
fn better_order(fight: &Combat, cards: &[Card]) -> Result<Option<Better>> {
    // In Duos only the first fight of a round has a start, because later boards are what is left.
    let Some(start) = &fight.start else {
        return Ok(None);
    };
    let played: Vec<usize> = (0..start.friendly.len()).collect();
    if played.len() < 2 {
        return Ok(None);
    }
    let scenario = observed::scenario_from_combat(fight, cards, StartMode::PreCombat)?;
    let compiled = compile_scenario(&scenario)?;
    let score = |result: &PermEval| {
        (result.wins as f32 + result.ties as f32 / 2.0) / result.completed.max(1) as f32
    };
    let (mut order, mut moved) = (played.clone(), Vec::new());
    let mut best = score(&compiled.eval_friendly_permutation(&played, TRIALS, 1));
    for needed in [GAIN / 2.0, SECOND_GAIN] {
        let tries = moves(&order, &moved);
        let orders: Vec<_> = tries.iter().map(|(_, next)| next.clone()).collect();
        let scores =
            run_in_live_pool(|| compiled.eval_friendly_permutations_par(&orders, TRIALS, 1));
        let top = scores.iter().map(score).zip(tries);
        let Some((points, (minion, next))) = top.max_by(|a, b| a.0.total_cmp(&b.0)) else {
            break;
        };
        if points < best + needed {
            break;
        }
        (best, order) = (points, next);
        moved.push(minion);
    }
    if moved.is_empty() {
        return Ok(None);
    }
    // The best of many tries looks better than it is, so both are played out again, in the same way
    // as in the game review.
    let before = simulate_order(fight, &played, cards)?;
    let after = simulate_order(fight, &order, cards)?;
    let sure = before.unsure.is_empty() && after.unsure.is_empty();
    let better = after.win - before.win >= GAIN && after.expected() - before.expected() >= GAIN;
    Ok((sure && better).then_some(Better {
        order,
        moved,
        before,
        after,
    }))
}

fn order(id: FightId, fight: &Combat, better: Better, cards: &Cards) -> Finding {
    let own = fight.start.as_ref().map(|start| start.friendly.as_slice());
    let name = |index: usize| {
        let minion = own.and_then(|own| own.get(index));
        let card = minion.and_then(|minion| cards.normal(minion.card_id.as_deref()?));
        card.map_or("a minion", |card| card.name.as_str())
    };
    let places = better.moved.iter().filter_map(|&minion| {
        let place = better.order.iter().position(|&other| other == minion)?;
        Some(match place {
            0 => format!("{} on the far left", name(minion)),
            last if last + 1 == better.order.len() => {
                format!("{} on the far right", name(minion))
            }
            _ => {
                let left = better.order[place - 1];
                format!("{} to the right of {}", name(minion), name(left))
            }
        })
    });
    let places: Vec<_> = places.collect();
    Finding {
        title: format!("Minion order in turn {}", id.0),
        text: format!(
            "With {}, you'd have had a {} chance to win instead of {}.",
            places.join(" and "),
            percent(better.after.win),
            percent(better.before.win)
        ),
        fight: id,
        cost: better.after.expected() - better.before.expected(),
        order: Some(better.order),
    }
}

/// The point from which the player was hardly ever favored again. One easy fight in between, such as
/// one against a ghost, changes nothing.
fn behind(fights: &[Fought], luck: Option<&Luck>) -> Option<Finding> {
    let mut own: Vec<(FightId, f32)> = Vec::new();
    for fought in fights.iter().filter(|fought| !fought.partner) {
        // In Duos the later fights of a round only have what is left of the board.
        if let Some(odds) = fought.sure()
            && own.last().is_none_or(|(id, _)| id.0 != fought.id.0)
        {
            own.push((fought.id, odds.expected()));
        }
    }
    let under = |chance: f32| chance < 0.5;
    let lost = |part: &[(FightId, f32)]| part.iter().filter(|(_, chance)| under(*chance)).count();
    let start = (0..own.len()).find(|&start| {
        let part = &own[start..];
        under(part[0].1) && part.len() >= 3 && lost(part) * 4 >= part.len() * 3
    })?;
    let part = &own[start..];
    let count = match (lost(part), part.len()) {
        (lost, all) if lost == all => format!("all {all} fights"),
        (lost, all) => format!("{lost} of {all} fights"),
    };
    let mut text = if start == 0 {
        format!("You were the underdog in {count}.")
    } else {
        let turn = part[0].0.0;
        format!("From turn {turn} on, you were the underdog in {count}.")
    };
    if luck.is_some_and(|luck| luck.level() == 0) {
        text.push_str(" Luck made little difference.");
    }
    Some(Finding {
        title: if start == 0 {
            "Behind from the start"
        } else {
            "Falling behind"
        }
        .into(),
        text,
        fight: part[0].0,
        order: None,
        cost: part.iter().map(|(_, chance)| (0.5 - chance).max(0.0)).sum(),
    })
}

/// Results that were far from the odds.
fn lucky(fights: &[Fought], luck: Option<&Luck>) -> Option<Finding> {
    let luck = luck.filter(|luck| luck.level() != 0)?;
    let bad = luck.wins < 0.0;
    // Those that went the same way as the whole match.
    let known = fights
        .iter()
        .filter_map(|fought| Some((fought.id, fought.sure()?, fought.result?)));
    let surprises: Vec<_> = known
        .filter(|(_, _, result)| if bad { *result <= 0 } else { *result >= 0 })
        .collect();
    let chance = |(_, odds, result): &(FightId, &Odds, i8)| odds.chance_of(*result);
    let fight = surprises
        .iter()
        .min_by(|a, b| chance(a).total_cmp(&chance(b)))?
        .0;
    let mut text = format!("You had {}.", luck.detail());
    if bad {
        let favored = surprises.iter().filter(|(_, odds, _)| odds.win > 0.5);
        match favored.count() {
            0 => {}
            1 => text.push_str(" You didn't win one fight you were favored in."),
            count => text.push_str(&format!(
                " You didn't win {count} fights you were favored in."
            )),
        }
    } else {
        text.push_str(" The same boards would often do worse.");
    }
    Some(Finding {
        title: if bad { "Bad luck" } else { "Good luck" }.into(),
        text,
        fight,
        order: None,
        // Good luck is nice to know, but nothing to work on.
        cost: luck.wins.abs() * if bad { 1.0 } else { 0.5 },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fought(round: u32, win: f32, result: i8) -> Fought {
        Fought {
            id: (round, 1),
            partner: false,
            result: Some(result),
            odds: Some(Odds {
                win,
                loss: 1.0 - win,
                ..Odds::default()
            }),
        }
    }

    fn found(fights: &[Fought]) -> Vec<(String, String, FightId)> {
        let findings = review(fights, |_| None, &Data::default()).unwrap();
        let parts = findings
            .into_iter()
            .map(|finding| (finding.title, finding.text, finding.fight));
        parts.collect()
    }

    fn match_of(fights: &[(f32, i8)]) -> Vec<Fought> {
        let fights = fights.iter().zip(1..);
        fights
            .map(|(&(win, result), round)| fought(round, win, result))
            .collect()
    }

    #[test]
    fn tells_from_which_turn_the_player_was_behind() {
        let mut fights = match_of(&[
            (1.0, 1),
            (0.9, 1),
            (0.1, -1),
            (0.0, -1),
            (1.0, 1),
            (0.2, -1),
            (0.0, -1),
        ]);
        let expected = (
            "Falling behind".to_owned(),
            "From turn 3 on, you were the underdog in 4 of 5 fights. Luck made little difference."
                .to_owned(),
            (3, 1),
        );
        assert_eq!(found(&fights), [expected]);
        // The partner's fights and guesses say nothing about the player's board.
        fights[2].partner = true;
        fights[3].odds.as_mut().unwrap().unsure.push("X".into());
        assert!(found(&fights).is_empty());
    }

    #[test]
    fn a_comeback_was_not_falling_behind() {
        let fights = [(0.0, -1), (0.0, -1), (0.0, -1), (0.9, 1), (0.9, 1)];
        assert!(found(&match_of(&fights)).is_empty());
        // One easy fight at the end is no comeback.
        let fights = [(0.0, -1), (0.0, -1), (0.0, -1), (1.0, 1)];
        let texts = found(&match_of(&fights));
        assert_eq!(texts[0].0, "Behind from the start");
        let texts = found(&match_of(&[(0.0, -1); 4]));
        assert!(
            texts[0]
                .1
                .starts_with("You were the underdog in all 4 fights.")
        );
    }

    #[test]
    fn luck_is_told_only_when_it_was_unusual() {
        let unlucky = found(&match_of(&[(0.9, -1), (0.8, -1), (1.0, 1), (0.95, 1)]));
        let text =
            "You had 2 fewer wins than expected. You didn't win 2 fights you were favored in.";
        assert_eq!(unlucky, [("Bad luck".into(), text.into(), (1, 1))]);
        let lucky = found(&match_of(&[(0.2, 1), (0.1, 1), (1.0, 1)]));
        assert_eq!((lucky[0].0.as_str(), lucky[0].2), ("Good luck", (2, 1)));
        assert!(found(&match_of(&[(1.0, 1), (0.0, -1), (0.6, 1)])).is_empty());
        // Without odds there is nothing to say, which is not the same as a normal match.
        let mut unknown = fought(1, 0.5, 1);
        unknown.odds = None;
        assert_eq!(review(&[unknown], |_| None, &Data::default()), None);
    }

    #[test]
    fn every_move_is_tried_once() {
        let all = moves(&[0, 1, 2], &[]);
        assert_eq!(all.len(), 4);
        assert!(all.iter().all(|(_, order)| *order != [0, 1, 2]));
        assert!(
            moves(&[0, 1, 2], &[0])
                .iter()
                .all(|(minion, _)| *minion != 0)
        );
        assert_eq!(moves(&(0..7).collect::<Vec<_>>(), &[]).len(), 36);
    }

    fn duel(own: &[(i32, i32, &[&str])], other: &[(i32, i32, &[&str])]) -> Combat {
        let side = |minions: &[(i32, i32, &[&str])], first: usize| -> Vec<serde_json::Value> {
            let minions = minions.iter().enumerate();
            minions
                .map(|(index, (attack, health, keywords))| {
                    serde_json::json!({"entity_id": first + index, "card_id": "DUAL",
                        "position": index + 1, "attack": attack, "health": health,
                        "keywords": keywords, "golden": false, "tavern_tier": 1})
                })
                .collect()
        };
        let fighter = serde_json::json!({"tavern_tier": 1, "effective_health": 30});
        let seen = |count: usize, first: usize| {
            let minions: Vec<_> = (first..first + count)
                .map(|id| serde_json::json!({"entity_id": id}))
                .collect();
            serde_json::json!({"seat": 1, "player": null, "hero": null, "minions": minions})
        };
        serde_json::from_value(serde_json::json!({
            "round": 1, "clock": "", "expected_opponent_seat": null,
            "observed_opponent_seat": null, "observed_opponent_hero": null,
            "observed_ghost": null, "friendly": [], "opposing": [],
            "start": {"clock": "", "friendly": side(own, 10), "opposing": side(other, 20),
                "setup": {"friendly": fighter, "opposing": fighter,
                    "damage_cap": "uncapped", "first_attacker": null},
                "snapshot": {"clock": "", "game": null, "friendly": seen(own.len(), 10),
                    "opposing": seen(other.len(), 20)}}
        }))
        .unwrap()
    }

    #[test]
    fn a_better_order_is_found_and_described() {
        let cards = std::sync::Arc::new(crate::cards::tests::sample_sim());
        // The player attacks first. If the 9/1 goes first, it only breaks the shield.
        let fight = duel(
            &[(9, 1, &[]), (1, 1, &[]), (0, 1, &[])],
            &[(5, 9, &["DIVINE_SHIELD"])],
        );
        let better = better_order(&fight, &cards).unwrap().unwrap();
        assert_eq!(better.before.win, 0.0);
        assert!((0.4..0.6).contains(&better.after.win));
        let place = |minion| better.order.iter().position(|&own| own == minion);
        assert!(place(1) < place(0));
        let names = crate::cards::tests::sample();
        let finding = order((4, 1), &fight, better, &names);
        assert_eq!(finding.title, "Minion order in turn 4");
        assert!(
            finding.text.starts_with("With Dual ") && finding.text.ends_with(" instead of 0%."),
            "{}",
            finding.text
        );
        // The whole way, with odds that were saved during the match.
        let data = Data {
            cards: names,
            sim_cards: cards.clone(),
            ..Data::default()
        };
        let told = |win: f32| {
            let load = |_| Some(Fight(std::sync::Arc::new(fight.clone())));
            review(&[fought(4, win, -1)], load, &data).unwrap().len()
        };
        assert_eq!(told(0.0), 1);
        // An older simulator thought otherwise.
        assert_eq!(told(0.3), 0);
        // Nothing can be done against this.
        let hopeless = duel(&[(1, 1, &[]), (2, 1, &[])], &[(9, 90, &[])]);
        assert_eq!(better_order(&hopeless, &cards).unwrap(), None);
    }
}
