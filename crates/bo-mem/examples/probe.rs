//! Prints what can be read from the running game.

#[cfg(any(windows, target_os = "macos"))]
fn main() {
    use bo_mem::GameProcess;
    use std::time::Instant;

    let Some(id) = GameProcess::id() else {
        println!("Hearthstone is not running");
        return;
    };
    #[cfg(target_os = "macos")]
    println!("allowed: {}", bo_mem::authorize());
    let started = Instant::now();
    match GameProcess::attach(id) {
        Ok(reader) => {
            println!("attached in {:.1?}", started.elapsed());
            let started = Instant::now();
            println!("races: {:?}", reader.lobby_races());
            println!("rating: {:?}", reader.rating(false));
            println!("Duos rating: {:?}", reader.rating(true));
            // Names are personal data, so only their number is printed.
            println!(
                "players: {:?}",
                reader.players().map(|players| players.len())
            );
            println!("read in {:.1?}", started.elapsed());
        }
        Err(error) => println!("failed after {:.1?}: {error}", started.elapsed()),
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
fn main() {}
