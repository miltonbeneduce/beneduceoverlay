# Notices

BeneduceOverlay is an unofficial fan project, licensed under GPL-3.0-or-later (see `LICENSE`).
It is not affiliated with or endorsed by Blizzard Entertainment. Hearthstone and its card names,
mechanics and artwork are trademarks and/or copyrights of Blizzard Entertainment, Inc.

## Vendored code

`crates/vendor/` contains crates copied from [cinder](https://github.com/megusto0/cinder-hs),
Copyright its authors, licensed GPL-3.0-or-later.

- Upstream commit: `f246baa0cb94a646a578d063446ea820a83f8c8a` (2026-12-22)
- Copied unmodified: `bg-sim-core`, `bg-state-engine`, `bg-card-db`, `bg-log-watcher`
- `crates/vendor/examples/` holds three upstream example files used by those crates' tests

Keep the vendored crates unmodified so upstream patch updates can be copied over. If a local change
becomes necessary, list it here.
