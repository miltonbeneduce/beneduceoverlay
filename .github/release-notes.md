## Fixes for the new macOS version, and for Windows

### Which download?

| Your computer | Download under "Assets" | Instructions |
| --- | --- | --- |
| **Windows** | `BeneduceOverlay-0.3.2-windows.zip` | [Install on Windows](https://github.com/miltonbeneduce/beneduceoverlay#install-on-windows) |
| **Mac** (macOS 12 or newer, Intel or Apple processor) | `BeneduceOverlay-0.3.2-mac.zip` | [Install on a Mac](https://github.com/miltonbeneduce/beneduceoverlay#install-on-a-mac) |

The instructions are also inside each download.

**On a Mac:** Hearthstone stops writing its log at about 10 MB, and the overlay may then stop during long matches. The instructions explain [how to remove that limit](https://github.com/miltonbeneduce/beneduceoverlay#remove-hearthstones-log-limit-on-a-mac), what it does and what the risks are.

### Fixed

- **Your rating before the first match:** the panel "This session" could be missing on the Battlegrounds screen, because Hearthstone did not log which screen was open. The overlay now switches that on, and asks you to restart Hearthstone once if needed.
- **Restarting Hearthstone:** the overlay no longer closes when you restart the game because it asked for that.
- **Reading your rating:** it keeps trying instead of giving up, for example while macOS waits for your password.
