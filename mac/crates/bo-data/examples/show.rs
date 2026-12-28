//! Loads the data and prints it: `show <cache folder> [race numbers of the lobby...]`

use bo_core::tribe;
use bo_data::{Bracket, comps, heroes::Ratings, store::Store};
use std::time::Instant;

fn main() {
    let mut args = std::env::args().skip(1);
    let folder = args.next().expect("cache folder");
    let races: Vec<i32> = args
        .map(|race| race.parse().expect("race number"))
        .collect();
    let lobby = tribe::lobby_from_races(&races).unwrap_or_default();
    let started = Instant::now();
    let (data, errors) = Store::new(folder.into()).load(Bracket(100));
    println!("loaded in {:.1?}, errors {errors:?}", started.elapsed());
    println!("lobby {lobby:?}");
    let ratings = Ratings::new(&data.heroes, &lobby);
    let mut heroes: Vec<_> = data
        .heroes
        .iter()
        .filter_map(|hero| Some((hero, ratings.get(&hero.id)?)))
        .collect();
    heroes.sort_by(|a, b| a.1.average.total_cmp(&b.1.average));
    for (hero, rating) in heroes.iter().take(6).chain(heroes.iter().rev().take(2)) {
        println!(
            "{:?} {:.2} (all lobbies {:.2}) picked {:.0}% of offers, {} games, {}",
            rating.tier,
            rating.average,
            hero.average,
            rating.pick_rate * 100.0,
            rating.games,
            data.cards.get(&hero.id).map_or("?", |card| &card.name),
        );
    }
    for comp in comps::available(&data.comps, &data.cards, &lobby, Bracket(100)) {
        let names = |cards: &[comps::CompCard]| {
            let names: Vec<_> = cards.iter().map(|card| card.name.as_str()).collect();
            names.join(", ")
        };
        println!(
            "{:.2} top4 {:.0}% {:>6} games  {}: [{}] + [{}]",
            comp.average,
            comp.top_four * 100.0,
            comp.games,
            comp.name,
            names(&comp.core),
            names(&comp.addons),
        );
    }
}
