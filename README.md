# BeneduceOverlay

A lightweight Hearthstone **Battlegrounds** (Solo) overlay for Windows, written in Rust.

Status: early development. Working today: turn counter and actions-per-minute counter.

## Run

```powershell
cargo run --release -p overlay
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

## Check

```powershell
cargo fmt --check -p bo-core -p overlay
cargo clippy -p bo-core -p overlay --all-targets --no-deps -- -D warnings
cargo test --workspace
```

Licensed under GPL-3.0-or-later. See `LICENSE` and `NOTICE.md`.
