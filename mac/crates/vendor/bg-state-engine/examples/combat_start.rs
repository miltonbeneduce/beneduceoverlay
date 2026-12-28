//! Compares the board logged before Start of Combat with the board at the first attack.
//!
//! `cargo run --release -p bg-state-engine --example combat_start -- <Power.log>...`
use bg_state_engine::Minion;
use std::{env, fs::File, io::BufReader};

fn describe(board: &[Minion]) -> String {
    board
        .iter()
        .map(|m| {
            format!(
                "{}:{}/{}",
                m.card_id.as_deref().unwrap_or("?"),
                m.attack.unwrap_or(-1),
                m.health.unwrap_or(-1)
            )
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn main() {
    for path in env::args().skip(1) {
        let log = BufReader::new(File::open(&path).unwrap());
        for recorded in bg_state_engine::replay::matches(log).unwrap() {
            for fight in &recorded.fights {
                let start = fight.start.as_deref();
                let same = start.map(|start| {
                    describe(&start.friendly) == describe(&fight.friendly)
                        && describe(&start.opposing) == describe(&fight.opposing)
                });
                println!(
                    "match {} round {:2} · damage {:?} · start {:?} · same board {:?}",
                    recorded.match_number,
                    fight.round,
                    fight.observed_damage,
                    start.map(|start| start.clock.as_str()),
                    same
                );
                if same == Some(false) {
                    let start = start.unwrap();
                    println!("   start  F {}", describe(&start.friendly));
                    println!("   attack F {}", describe(&fight.friendly));
                    println!("   start  O {}", describe(&start.opposing));
                    println!("   attack O {}", describe(&fight.opposing));
                }
            }
        }
    }
}
