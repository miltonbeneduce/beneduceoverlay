//! Lists the odds and the effects left out of the simulation for every fight in saved logs.
//!
//! `cargo run --release -p bg-sim-core --example unsupported -- <bg-cards.bin> <Power.log>...`
//! Set `ROUND=<n>` to print the unsupported effects of that round.
use bg_sim_core::{Settings, observed};
use std::{env, fs, fs::File, io::BufReader};

fn main() {
    let mut args = env::args().skip(1);
    let cards_path = args
        .next()
        .expect("usage: unsupported <bg-cards.bin> <Power.log>...");
    let raw = fs::read(&cards_path).unwrap();
    let cards = if cards_path.ends_with(".json") {
        bg_card_db::import_with_text_slice(&raw)
            .unwrap()
            .into_iter()
            .map(|(card, _)| card)
            .collect()
    } else {
        bg_card_db::decode(&raw).unwrap()
    };
    let verbose_all = env::var("ROUND").ok().as_deref() == Some("all");
    let verbose: Option<u32> = env::var("ROUND").ok().and_then(|round| round.parse().ok());
    for path in args {
        let log = BufReader::new(File::open(&path).unwrap());
        for recorded in bg_state_engine::replay::matches(log).unwrap() {
            for fight in &recorded.fights {
                let settings = Settings {
                    iterations: 2000,
                    ..Settings::default()
                };
                let name = path.rsplit(['/', '\\']).next().unwrap_or(&path);
                match observed::estimate(fight, &cards, settings) {
                    Ok(estimate) => {
                        let sim = &estimate.simulation;
                        let percent =
                            |count: u32| count as f64 * 100.0 / sim.completed.max(1) as f64;
                        println!(
                            "{name} match {} round {:2} · Win {:5.1} Tie {:5.1} Loss {:5.1} · logged damage {:?} · unsupported {}",
                            recorded.match_number,
                            fight.round,
                            percent(sim.wins),
                            percent(sim.ties),
                            percent(sim.losses),
                            fight.observed_damage,
                            estimate.unsupported_effects.len()
                        );
                        if verbose_all || verbose == Some(fight.round) {
                            for effect in &estimate.unsupported_effects {
                                println!("    {}", effect.describe());
                            }
                        }
                    }
                    Err(error) => println!(
                        "{name} match {} round {:2} · error: {error}",
                        recorded.match_number, fight.round
                    ),
                }
            }
        }
    }
}
