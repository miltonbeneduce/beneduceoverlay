//! Prints what stood out in every saved match: `feedback <cache folder> <history.db>`

use bo_data::{
    Bracket,
    feedback::{Fought, review},
    store::Store as Cache,
};
use bo_store::Store;
use std::{path::Path, time::Instant};

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [cache, database] = &args[..] else {
        anyhow::bail!("needs two paths");
    };
    let (data, _) = Cache::new(cache.into()).load(Bracket(100));
    let store = Store::open(Path::new(database))?;
    for game in store.games(u32::MAX)? {
        let rounds = store.rounds(game.id)?;
        let fights: Vec<_> = rounds.iter().map(Fought::from).collect();
        let started = Instant::now();
        let load = |fight| store.fight(game.id, fight).ok().flatten();
        let findings = review(&fights, load, &data);
        let mode = if game.duos { " (Duos)" } else { "" };
        println!(
            "\nmatch {}, place {}{mode}, {:.1?}",
            game.id,
            game.place,
            started.elapsed()
        );
        match findings {
            None => println!("  no odds"),
            Some(found) if found.is_empty() => println!("  nothing stood out"),
            Some(found) => {
                for finding in found {
                    println!("  {:?} {}: {}", finding.fight, finding.title, finding.text);
                }
            }
        }
    }
    Ok(())
}
