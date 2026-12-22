//! Simulates every fight of saved logs and compares the odds with what really happened:
//! `fights <cache folder> <Power.log>...`

use bg_sim_core::observed;
use bo_core::game::{Game, Stage};
use bo_data::{Bracket, odds, store::Store};
use std::{
    collections::BTreeMap,
    fs::File,
    io::{BufRead, BufReader},
    time::Instant,
};

fn main() {
    let mut args = std::env::args().skip(1);
    let folder = args.next().expect("cache folder");
    let (data, errors) = Store::new(folder.into()).load(Bracket(100));
    assert!(errors.is_empty(), "{errors:?}");
    let (mut score, mut count, mut impossible, mut unsure) = (0.0, 0, 0, 0);
    for log in args {
        let (mut game, mut results) = (Game::default(), BTreeMap::new());
        for line in BufReader::new(File::open(&log).expect("log")).split(b'\n') {
            if !game.ingest(line.expect("line").trim_ascii_end()) {
                continue;
            }
            let view = game.view();
            if let Some(fight) = &view.fight
                && !results.contains_key(&(view.id, fight.0.round))
            {
                let started = Instant::now();
                let odds = odds::simulate(&fight.0, &data.sim_cards);
                results.insert(
                    (view.id, fight.0.round),
                    (odds, fight.0.clone(), started.elapsed()),
                );
            }
            for outcome in view.outcomes.iter() {
                assert!(
                    view.stage == Stage::GameOver || outcome.round < view.turn,
                    "revealed early"
                );
                let Some((odds, fight, time)) = results.get_mut(&(view.id, outcome.round)) else {
                    continue;
                };
                let Ok(result) = std::mem::replace(odds, Err(anyhow::anyhow!("printed"))) else {
                    continue;
                };
                if outcome.round == 1 {
                    println!("== match {}", view.match_number);
                }
                let hit =
                    [1, 0, -1].map(|sign| f32::from(u8::from(outcome.damage.signum() == sign)));
                score += [result.win, result.tie, result.loss]
                    .iter()
                    .zip(hit)
                    .map(|(p, hit)| (p - hit).powi(2) / 3.0)
                    .sum::<f32>();
                count += 1;
                impossible += i32::from(result.chance_of(outcome.damage) == 0.0);
                unsure += i32::from(!result.unsure.is_empty());
                println!(
                    "{} r{:>2} W{:5.1} T{:5.1} L{:5.1} lethal{:5.1} death{:5.1} dealt {:.1} taken {:.1} real Some({}) {time:.0?} ghost {} {:?}",
                    &fight.clock[..8],
                    fight.round,
                    result.win * 100.0,
                    result.tie * 100.0,
                    result.loss * 100.0,
                    result.kill * 100.0,
                    result.die * 100.0,
                    result.dealt,
                    result.taken,
                    outcome.damage,
                    observed::is_ghost(fight),
                    result.unsure
                );
            }
        }
        for opponent in game.view().opponents.iter() {
            println!("   {opponent:?}");
        }
    }
    println!(
        "{count} fights with a result, Brier {:.4}, impossible {impossible}, unsure {unsure}",
        score / count.max(1) as f32
    );
}
