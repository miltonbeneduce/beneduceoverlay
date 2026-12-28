# Beneduce Overlay

A free overlay for Hearthstone **Battlegrounds** (Solo and Duos) on Windows and macOS. It shows
statistics while you play and keeps a history of your matches. It never plays for you.

**[Download the latest version](https://github.com/miltonbeneduce/beneduceoverlay/releases/latest)**

**New: now also for macOS!** See [how to get started on a Mac](#on-a-mac).

![Game review: every fight of a match, with the odds of another order](docs/images/review.png)

## Get started

### On Windows

1. **[Download](https://github.com/miltonbeneduce/beneduceoverlay/releases/latest)** the file
   `BeneduceOverlay-….zip` (without `mac`) under "Assets".
2. Extract the zip anywhere.
3. Start `beneduce-overlay.exe`. If Windows warns about an unknown publisher, click
   "More info", then "Run anyway".
4. Set Hearthstone to windowed or borderless fullscreen. If the overlay asks you to restart
   Hearthstone, do that once.
5. Play Battlegrounds. The overlay appears by itself.

Right-click the tray icon beside the clock for settings, match history and game review.

### On a Mac

Needs macOS 12 or newer, with an Intel or Apple processor.

1. **[Download](https://github.com/miltonbeneduce/beneduceoverlay/releases/latest)** the file
   `BeneduceOverlay-…-mac.zip` under "Assets", and open it.
2. Drag **Beneduce Overlay** to your Applications folder and start it.
3. macOS blocks it the first time, because the app is not registered with Apple. Open
   **System Settings → Privacy & Security**, scroll down and click **Open Anyway**.
4. If the overlay asks you to restart Hearthstone, do that once.
5. Play Battlegrounds, in a window or in full screen. The overlay appears by itself.

Click the icon in the menu bar for settings, match history and game review. This is what the rest of
this page calls the tray menu. Everything works as on Windows, also the shortcut **Ctrl+F**.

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

### In Duos

- **Fights:** a round is up to three fights, because partners step in for each other. The odds are
  always for the two boards on screen. A partner who may still step in is not counted.
- **Opponents:** each team shows both players, and pointing at one shows both boards.
- **Statistics:** heroes and ratings are those of Duos. Nobody publishes comp statistics for Duos, so
  the comps are from Solo, and the overlay says so.

### Before and after

- **Lobby ratings:** the public ratings in your lobby, the average, and how you compare. Blizzard
  only publishes the top players (in Europe from about 8000), so in most lobbies nobody is listed.
- **Last match:** gold spent, refreshes, triples, damage, biggest minion and more, and what stood out:
  a minion order that would have won more often, unusual luck, or the turn from which you were behind.
- **This session:** your rating, places and luck since you started playing.

![The panels for the last match and the lobby ratings](docs/images/panels.png)

A picture of your final board is saved in the folder `Beneduce Overlay` in your pictures after each match.

![A saved picture of a final board](docs/images/final-board.png)

## Between matches

**History** shows your rating over time and how you do with each hero and comp, for Solo and Duos
apart.

![The match history](docs/images/history.png)

**Game review** (the picture at the top) shows every fight of a match with both boards and the odds.
Drag your minions into another order to see what the odds would have been. In Duos this works for the
first fight you play yourself in a round.

**What stood out** sums the match up in up to three sentences. Click one to see its fight, already in
the better order if it is about that. No AI is involved: every number comes from the same simulated
fights as the odds. Better orders are found with hindsight, because during the match you could not know
exactly what you would face.

Click the star of a match to make it a **favorite**. The fights of your latest 200 matches are kept,
and those of your favorites forever.

**Settings** switches every panel on or off, and changes the size and the accent colour.

## Privacy and safety

- **Your data stays on your computer.** History and settings are in `%APPDATA%\BeneduceOverlay`, or
  in `~/Library/Application Support/BeneduceOverlay` on a Mac. There is no account and nothing about
  your matches is sent anywhere.
- **What it downloads:** statistics from Firestone, card data and pictures from HearthstoneJSON, the
  public leaderboard from Blizzard, and once a day the number of the latest version from GitHub.
- **It reads the game's log.** To switch that log on, it changes one Hearthstone settings file,
  `log.config`, and keeps a backup. It changes nothing else in the game.
- **Reading the game's memory is optional.** The overlay asks before it does this, and works without
  it. It is used for the minion types in your lobby, and for ratings and names. Blizzard's rules do
  not allow programs that read the game's memory, so decide for yourself. You can change your answer
  in the tray menu. On a Mac, macOS may also ask for your password when Hearthstone starts, before it
  lets one program read the memory of another.

## Problems

| Problem | What to do |
| --- | --- |
| The overlay does not appear | Set Hearthstone to windowed or borderless fullscreen, and restart it once. |
| Ctrl+F does nothing | Another program uses that shortcut. Click "Find" in the overlay instead. |
| No ratings are shown | Allow "Read ratings from the game's memory" in the tray menu. |

**Updating:** quit the overlay in the tray menu, then replace the old files with the new ones. Your
history is kept, but once a new version has opened it, older versions can no longer read it.

**Removing:** delete the extracted folder. To remove your history and settings too, delete
`%APPDATA%\BeneduceOverlay` and `%LOCALAPPDATA%\BeneduceOverlay`. On a Mac, delete the app, and
`BeneduceOverlay` in `~/Library/Application Support` and `~/Library/Caches`.

## Build it yourself

With [Rust](https://rustup.rs) installed:

```powershell
cargo test
powershell -ExecutionPolicy Bypass -File scripts\release.ps1
```

The second command creates the zip in `target\dist`. On a Mac, it is `scripts/release-mac.sh`.

---

Unofficial fan project, not approved by Blizzard. Use it at your own risk. The pictures show sample
data. Hearthstone and its artwork belong to Blizzard Entertainment. Statistics by
[Firestone](https://www.firestoneapp.com). Fight simulation by
[cinder](https://github.com/megusto0/cinder-hs). [License](LICENSE) · [Notices](NOTICE.md)
