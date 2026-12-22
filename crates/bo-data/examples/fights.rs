//! Simulates every fight of saved logs and compares with what really happened:
//! `fights <HearthstoneJSON cards.json> <Power.log>...`

use bg_sim_core::{Settings, observed};
use std::{
    fs::File,
    io::BufReader,
    time::{Duration, Instant},
};

fn main() {
    let mut args = std::env::args().skip(1);
    let cards = bg_card_db::import(BufReader::new(
        File::open(args.next().expect("cards")).expect("cards file"),
    ))
    .expect("cards");
    let settings = Settings {
        iterations: 10_000,
        seed: 1,
        time_budget: Some(Duration::from_millis(1500)),
        precision: Some(1.0),
    };
    let (mut brier, mut count, mut impossible, mut unsure) = (0.0, 0, 0, 0);
    for log in args {
        for game in bg_state_engine::replay::matches(BufReader::new(File::open(&log).expect("log")))
            .expect("read")
        {
            println!("== match {} {}", game.match_number, game.mode);
            for fight in &game.fights {
                let started = Instant::now();
                let estimate = bg_sim_core::run_in_live_pool(|| {
                    observed::estimate_for_overlay_with_teammate(fight, None, &cards, settings)
                });
                match estimate {
                    Ok((mode, estimate)) => {
                        let sim = &estimate.simulation;
                        let pct = |n| f64::from(sim.resolved_pct(n));
                        let real = fight.observed_damage;
                        let chance = real.map(|real| {
                            pct(match real.signum() {
                                1 => sim.wins,
                                0 => sim.ties,
                                _ => sim.losses,
                            })
                        });
                        if let Some(real) = real {
                            count += 1;
                            for (sign, n) in [(1, sim.wins), (0, sim.ties), (-1, sim.losses)] {
                                let hit = if real.signum() == sign { 1.0 } else { 0.0 };
                                brier += (pct(n) / 100.0 - hit).powi(2) / 3.0;
                            }
                            impossible += i32::from(chance == Some(0.0));
                        }
                        let effects: Vec<_> = estimate
                            .unsupported_effects
                            .iter()
                            .map(|e| e.name.as_str())
                            .collect();
                        unsure += i32::from(!effects.is_empty());
                        println!(
                            "{} r{:>2} W{:5.1} T{:5.1} L{:5.1} lethal{:5.1} death{:5.1} avg {:?} real {:?} chance {:?} {:?} n{} {:.0?} ghost {} {effects:?}",
                            &fight.clock[..8.min(fight.clock.len())],
                            fight.round,
                            pct(sim.wins),
                            pct(sim.ties),
                            pct(sim.losses),
                            pct(sim.lethal),
                            pct(sim.death),
                            sim.damage.mean.map(|m| (m * 10.0).round() / 10.0),
                            real,
                            chance.map(f64::round),
                            mode,
                            sim.completed,
                            started.elapsed(),
                            observed::is_ghost(fight)
                        );
                    }
                    Err(error) => println!("r{} failed: {error:#}", fight.round),
                }
            }
        }
    }
    println!(
        "{count} fights with a result, Brier {:.3}, impossible {impossible}, with missing effects {unsure}",
        brier / f64::from(count.max(1))
    );
}
