//! Shows which minion types the shop gives away: `infer <cache folder> <Power.log>...`

use bo_core::game::{Game, Stage};
use bo_data::{Bracket, store::Store};
use std::{collections::BTreeMap, io::BufRead};

fn main() {
    let mut args = std::env::args().skip(1);
    let folder = args.next().expect("cache folder");
    let (data, _) = Store::new(folder.into()).load(Bracket(100));
    for log in args {
        let mut game = Game::default();
        let mut last = String::new();
        let mut offered = Vec::new();
        let file = std::fs::File::open(&log).expect("log file");
        for line in std::io::BufReader::new(file).split(b'\n') {
            if !game.ingest(line.expect("line").trim_ascii_end()) {
                continue;
            }
            let view = game.view();
            if *view.offered != offered {
                offered = view.offered.to_vec();
                println!("match {} offered {offered:?}", view.match_number);
            }
            if view.stage != Stage::Shop {
                continue;
            }
            let mut tribes: BTreeMap<_, u32> = BTreeMap::new();
            for card in view.shop_seen.iter().filter_map(|id| data.cards.get(id)) {
                if card.in_pool && !card.all_tribes && card.tribes.len() == 1 {
                    *tribes.entry(card.tribes[0]).or_default() += 1;
                }
            }
            let text = format!("{tribes:?}");
            if text != last {
                println!("match {} turn {}: {text}", view.match_number, view.turn);
                last = text;
            }
        }
    }
}
