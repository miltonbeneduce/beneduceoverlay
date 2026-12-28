//! Imports saved logs into a new history and prints it: `import <Logs folder> <cache folder> <new.db>`

use bo_data::{Bracket, store::Store as Cache};
use bo_store::{Store, import::import};
use std::{path::Path, time::Instant};

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [logs, cache, database] = &args[..] else {
        anyhow::bail!("needs three paths");
    };
    let (data, _) = Cache::new(cache.into()).load(Bracket(100));
    let mut store = Store::open(Path::new(database))?;
    let started = Instant::now();
    import(&mut store, Path::new(logs), &data)?;
    println!("imported in {:.1?}", started.elapsed());
    for game in store.games(100)? {
        let rounds = store.rounds(game.id)?;
        let odds = rounds.iter().filter(|round| round.odds.is_some()).count();
        println!("{game:?} rounds {} odds {odds}", rounds.len());
    }
    for duos in [false, true] {
        println!("{:?}", store.heroes(duos)?);
        println!("{:?}", store.comps(duos)?);
    }
    Ok(())
}
