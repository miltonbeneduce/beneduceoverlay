# Notices

BeneduceOverlay is an unofficial fan project, licensed under GPL-3.0-or-later (see `LICENSE`).
It is not affiliated with or endorsed by Blizzard Entertainment. Hearthstone and its card names,
mechanics and artwork are trademarks and/or copyrights of Blizzard Entertainment, Inc.

## Vendored code

`crates/vendor/` contains crates copied from [cinder](https://github.com/megusto0/cinder-hs),
Copyright its authors, licensed GPL-3.0-or-later.

- Upstream commit: `f246baa0cb94a646a578d063446ea820a83f8c8a` (2026-12-22)
- Copied unmodified: `bg-card-db`
- Copied and changed: `bg-log-watcher`, `bg-state-engine`, `bg-sim-core`, as listed below
- `crates/vendor/examples/` holds three upstream example files used by those crates' tests

The positions of the leaderboard portraits and of the cards the game enlarges
(`crates/bo-core/src/layout.rs`), and the rules for the buff counters
(`crates/bo-core/src/table.rs`) also come from cinder.

Keep changes to the vendored crates small so upstream patch updates can be copied over. Each one is
marked with `Local change:` in the code and listed here (all made in December 2026):

- `bg-state-engine`: tells the partners of Duos apart, so that every fight of a round is recorded
  with the right players; the last fighters decide the round; remembers which minions already had
  their turn to attack.
- `bg-sim-core`: a board that fights again in Duos keeps its order of attack; Y'Shaarj left over from
  an earlier fight no longer brings back itself, and is reported as uncertain; the bonus of Tavern
  spells also comes from the player's own tags; its threads run at a lower priority on a Mac too.
- `bg-log-watcher`: finds the game's logs and `log.config` on a Mac.

## Font on a Mac

Windows draws text with its own font, Segoe UI. The version for a Mac contains
[Selawik](https://github.com/microsoft/Selawik) by Microsoft instead, which is made to replace it.
Copyright 2015, Microsoft Corporation, with Reserved Font Name Selawik, licensed under the SIL Open
Font License 1.1 (see `assets/selawik/LICENSE.txt`).

## Memory layout

The Mono runtime layout in `crates/bo-mem` follows
[unityspy](https://github.com/hackf5/unityspy), used under the licence below. The values for a Mac were
computed from the headers of [Unity's Mono](https://github.com/Unity-Technologies/mono).

```text
MIT License

Copyright (c) 2019 brian t

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## Data

Downloaded at run time and not part of this repository:

- Card data and artwork: [HearthstoneJSON](https://hearthstonejson.com). The artwork belongs to
  Blizzard Entertainment, Inc.
- Hero and comp statistics: [Firestone](https://www.firestoneapp.com)
- Leaderboard: [Blizzard Entertainment](https://hearthstone.blizzard.com/en-us/community/leaderboards)
