# Beneduce Overlay

A free overlay for Hearthstone **Battlegrounds** (Solo) on Windows. It shows statistics while you
play and keeps a history of your matches. It never plays for you.

**[Download the latest version](https://github.com/miltonbeneduce/beneduceoverlay/releases/latest)**

![Game review: every fight of a match, with the odds of another order](docs/images/review.png)

## Get started

1. **[Download](https://github.com/miltonbeneduce/beneduceoverlay/releases/latest)** the file
   `BeneduceOverlay-….zip` under "Assets".
2. Extract the zip anywhere.
3. Start `beneduce-overlay.exe`. If Windows warns about an unknown publisher, click
   "More info", then "Run anyway".
4. Set Hearthstone to windowed or borderless fullscreen. If the overlay asks you to restart
   Hearthstone, do that once.
5. Play Battlegrounds. The overlay appears by itself.

Right-click the tray icon beside the clock for settings, match history and game review.

## During a match

### Picking a hero

Every hero you are offered shows its average place, how often it ends in each place, and your own
results with it. The numbers are adjusted for the minion types in your lobby.

![Statistics above four heroes](docs/images/heroes.png)

### In the shop

- **Comps:** the comps that do best with the minion types in your lobby. Click one to see its cards.
- **Card browser:** all minions, Tavern spells and timewarp cards your lobby can have, by tier and
  grouped by type. Press **Ctrl+F** to search by name.
- **Counters:** collected buffs, large stats below your minions, your deity's size and the turns
  until the next Timewarped Tavern.
- **Turn and speed:** the turn number and your actions per minute.

![Comps, the cards of a comp and the card browser](docs/images/shop.png)

### In a fight

The odds to win, tie or lose, the average damage, and the chance that someone is defeated. Afterwards
you see how likely the result was, and whether you have been lucky this match.

![Odds of a fight, and the luck so far](docs/images/fight.png)

If a card cannot be simulated exactly, the overlay says that the odds are only a guess.

### Opponents

Beside each opponent you see their Tavern tier and main minion type. Point at one for the board and
the deity from your last fight against them. Only things you have already seen are shown.

![The last known board of an opponent](docs/images/opponent.png)

### Before and after

- **Lobby ratings:** the public ratings in your lobby, the average, and how you compare. Blizzard
  only publishes the top players (in Europe from about 8000), so in most lobbies nobody is listed.
- **Last match:** gold spent, refreshes, triples, damage, biggest minion and more.
- **This session:** your rating, places and luck since you started playing.

![The panels for the last match and the lobby ratings](docs/images/panels.png)

A picture of your final board is saved in `Pictures\Beneduce Overlay` after each match.

![A saved picture of a final board](docs/images/final-board.png)

## Between matches

**History** shows your rating over time and how you do with each hero and comp.

![The match history](docs/images/history.png)

**Game review** (the picture at the top) shows every fight of a match with both boards and the odds.
Drag your minions into another order to see what the odds would have been. This works for your latest
200 matches.

**Settings** switches every panel on or off, and changes the size and the accent colour.

## Privacy and safety

- **Your data stays on your PC.** History and settings are in `%APPDATA%\BeneduceOverlay`. There is no
  account and nothing about your matches is sent anywhere.
- **What it downloads:** statistics from Firestone, card data and pictures from HearthstoneJSON, the
  public leaderboard from Blizzard, and once a day the number of the latest version from GitHub.
- **It reads the game's log.** To switch that log on, it changes one Hearthstone settings file,
  `log.config`, and keeps a backup. It changes nothing else in the game.
- **Reading the game's memory is optional.** The overlay asks before it does this, and works without
  it. It is used for the minion types in your lobby, and for ratings and names. Blizzard's rules do
  not allow programs that read the game's memory, so decide for yourself. You can change your answer
  in the tray menu.

## Problems

| Problem | What to do |
| --- | --- |
| The overlay does not appear | Set Hearthstone to windowed or borderless fullscreen, and restart it once. |
| Ctrl+F does nothing | Another program uses that shortcut. Click "Find" in the overlay instead. |
| No ratings are shown | Allow "Read ratings from the game's memory" in the tray menu. |
| Duos does not work | Only Solo is supported. |

**Updating:** quit the overlay in the tray menu, then replace the old files with the new ones. Your
history is kept. After version 0.2.0 has opened it, version 0.1.0 can no longer read it.

**Removing:** delete the extracted folder. To remove your history and settings too, delete
`%APPDATA%\BeneduceOverlay` and `%LOCALAPPDATA%\BeneduceOverlay`.

## Build it yourself

With [Rust](https://rustup.rs) installed:

```powershell
cargo test
powershell -ExecutionPolicy Bypass -File scripts\release.ps1
```

The second command creates the zip in `target\dist`.

---

Unofficial fan project, not approved by Blizzard. Use it at your own risk. The pictures show sample
data. Hearthstone and its artwork belong to Blizzard Entertainment. Statistics by
[Firestone](https://www.firestoneapp.com). Fight simulation by
[cinder](https://github.com/megusto0/cinder-hs). [License](LICENSE) · [Notices](NOTICE.md)
