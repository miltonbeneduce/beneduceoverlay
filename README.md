# BeneduceOverlay

A lightweight Hearthstone **Battlegrounds** (Solo) overlay for Windows, written in Rust.

## Install

1. Download the zip from the [latest release](https://github.com/miltonbeneduce/beneduceoverlay/releases/latest)
   and extract it anywhere.
2. Start `beneduce-overlay.exe`. Windows may warn about an unknown publisher, because the program is
   not signed.
3. If the overlay says that game logging is now switched on, restart Hearthstone once.

The overlay lives in the tray, appears during a match and closes together with Hearthstone. It never
updates itself: once a day it asks GitHub for the latest version number and tells you if there is a
newer one. That can be switched off.

## What it shows

- **Hero statistics** while picking: tier, average placement, pick rate and 1st to 8th place bars,
  with tier and average adjusted for the minion types in the lobby
- **Comp list** in the shop: the comps this lobby allows, best average placement first. Click one to
  see its cards as they look in the game, hold the mouse on a card to enlarge it, and click "All
  comps" to go back
- **Fight odds** during combat: win, tie and loss, chance of lethal for both sides and average damage.
  If a minion on the board cannot be simulated, the panel says that the odds are only a guess
- **Luck**: after each fight, how likely its result was, and how many wins you are above or below what
  the odds promised in this match
- **Opponents**: tavern tier and main minion type beside each portrait on the leaderboard. Hold the
  mouse on a portrait to see their triples and the board from your last fight against them
- **Minion browser**: buttons for each tier open every minion and Tavern spell this lobby can have,
  as real cards. "Warp" does the same for the Timewarped Tavern on turns 6 and 9
- **Card search**: press Ctrl+F during a match (or click "Find") and type a name or a word from the
  card. Enter gives the keyboard back to the game, Esc closes the search
- **Large minion stats** below your own minions, and **buff counters** beside your hero power: Blood
  Gems, Tavern spell bonus, extra stats in the shop, gold next turn and more. Both only in the shop
- **Deity and timewarps**: the size of your deity once you have one, and when the next timewarp comes
- **Session recap** on the Battlegrounds screen: rating, places, average and luck since your last
  break of three hours
- **History** of every match with both boards, odds and result of each fight. It includes matches
  from the logs Hearthstone still keeps, and shows your own average with a hero while picking
- Turn counter and actions-per-minute counter

Every panel can be switched off in the tray menu.

"History, game review and settings…" in the tray menu opens a window with

- **History**: your averages, a rating graph, and your results with each hero and comp
- **Game review**: every fight of a match with both boards, the odds, the result and your luck
- **Settings**: every panel, size and colour, and which players the statistics come from

## Build and run

```powershell
cargo build --release
target\release\beneduce-overlay.exe
```

Hearthstone must run windowed or in borderless fullscreen. Settings live in the tray menu and in
`%APPDATA%\BeneduceOverlay\settings.toml`.

Without the game, replay a saved log (raw logs contain account IDs, so never commit them):

```powershell
cargo run --release -p overlay -- --replay "C:\path\to\Power_old.log" --speed 60
cargo run --release -p bo-core --bin bo-replay -- "C:\path\to\Power_old.log"
```

## What it does and does not do

It reads the log file Hearthstone writes. It never sends input to the game, injects code, intercepts
network traffic or skips combat. Blizzard does not officially approve any tracker, so use is at your
own risk.

**Memory reading is optional.** The log does not contain the lobby's minion types, your rating or the
names of your opponents. On the first start the overlay asks whether it may read them from the
game's memory. It opens the game with query and read rights only, and just for the moment of each
read. This raises the risk, because Blizzard's rules do not allow programs that read the game's
memory. Without it, the types are worked out from Bob's shop or picked by hand in the tray menu, and
ratings are not shown. Types and ratings can be switched off separately.

**Network.** It asks GitHub for the latest version number once a day. It downloads card data and
pictures from [HearthstoneJSON](https://hearthstonejson.com) and statistics from
[Firestone](https://www.firestoneapp.com), at most every 8 hours (pictures only once), and keeps
them in `%LOCALAPPDATA%\BeneduceOverlay\cache`. If your rating is close enough to
[Blizzard's public leaderboard](https://hearthstone.blizzard.com/en-us/community/leaderboards) that
an opponent may be on it, it downloads that list once a day and looks the names up on this PC. Nothing
about you or your matches is uploaded. The history stays in `%APPDATA%\BeneduceOverlay\history.db`.

## How the statistics are worked out

- **Lobby adjustment:** Firestone publishes each hero's average with each type in the lobby. The
  five effects are added up, corrected for types sharing the lobby, and shrunk by how much of them
  is likely chance. The place bars and pick rate are not adjusted.
- **Tiers** rank the heroes for this lobby: S is the best 10%, A the next 20%, B 30%, C 25%, D 15%.
- **Core cards** are on at least half of a comp's sampled final boards. Comps with fewer than 200
  games are hidden.
- **Fight odds** come from up to 10,000 simulated fights, from the boards as the fight began. In 112
  fights from saved logs, no result was one they had called impossible. In the 105 of those that
  Hearthstone Deck Tracker logged too, they were as accurate as its Bob's Buddy. A tie counts as half
  a win for luck, and guesses do not count.
- **Results are never shown early.** Hearthstone logs a fight before it plays it. The overlay waits
  until you have seen the end.

## Check

```powershell
cargo fmt --check -p bo-core -p bo-data -p bo-mem -p bo-store -p companion -p overlay
cargo clippy -p bo-core -p bo-data -p bo-mem -p bo-store -p companion -p overlay --all-targets --no-deps -- -D warnings
cargo test --workspace
```

## Release

`scripts\release.ps1` builds both programs and writes `target\dist\BeneduceOverlay-<version>.zip`.
Raise `version` in `Cargo.toml` first, then attach the zip to a GitHub release with the tag
`v<version>`. The overlay compares that tag with its own version.

Before sharing it with more than a few friends, ask Firestone's author: the statistics are theirs.

Licensed under GPL-3.0-or-later. See `LICENSE` and `NOTICE.md`.
