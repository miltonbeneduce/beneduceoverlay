//! Prints what the overlay would have shown for a saved log.

use bo_core::{clock::line_clock_ms, game::Game, game::Stage};
use std::{env, fs::File, io::BufRead, io::BufReader, time::Instant};

fn main() -> anyhow::Result<()> {
    let path = env::args_os()
        .nth(1)
        .ok_or_else(|| anyhow::anyhow!("usage: bo-replay <Power.log>"))?;
    let mut reader = BufReader::with_capacity(1 << 20, File::open(path)?);
    let (mut game, mut line, mut lines) = (Game::default(), Vec::new(), 0u64);
    let mut shown = (Stage::Idle, 0);
    let started = Instant::now();
    while reader.read_until(b'\n', &mut line)? > 0 {
        lines += 1;
        let text = line.trim_ascii_end();
        if game.ingest(text) {
            let view = game.view();
            if (view.stage, view.turn) != shown {
                shown = (view.stage, view.turn);
                let now = line_clock_ms(text).unwrap_or_default();
                println!(
                    "{} {:?} turn {} | APM {:?} avg {:?} | {} actions",
                    String::from_utf8_lossy(text.get(2..10).unwrap_or_default()),
                    view.stage,
                    view.turn,
                    view.apm.turn(now),
                    view.apm.average(now),
                    view.apm.total_actions(),
                );
            }
        }
        line.clear();
    }
    if let Some(end) = game.snapshot() {
        println!(
            "hero {:?} | placement {:?} | tribes {:?} | {} fights",
            end.local_hero,
            end.observed_placement,
            end.active_tribes,
            end.fights.len()
        );
    }
    println!("log complete: {}", game.view().log_complete);
    println!("{lines} lines in {:.1?}", started.elapsed());
    Ok(())
}
