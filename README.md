<p align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/logo/poex2-symbol-hero.png"><img src="assets/logo/poex2-symbol-black.png" alt="PoEx2 logo" height="140"></picture></p>

# PoEx2

<p align="center">
  <a href="https://github.com/onekill0503/poex2/releases/latest"><img alt="Latest version" src="https://img.shields.io/github/v/release/onekill0503/poex2?label=latest&color=b08d57"></a>
  <a href="https://github.com/onekill0503/poex2/releases/latest"><img alt="VirusTotal scan in the release notes" src="https://img.shields.io/badge/VirusTotal-scanned-3a5bd9?logo=virustotal&logoColor=white"></a>
  <a href="https://github.com/onekill0503/poex2/releases/latest"><img alt="Downloads" src="https://img.shields.io/github/downloads/onekill0503/poex2/total?color=555"></a>
</p>

A small, fast price-check overlay for **Path of Exile 2** on Windows, with an
experimental macOS version.

Hover an item, press a key, and see what it's worth without leaving the game. PoEx2 is a
single lightweight app (no browser inside, well under 100 MB of memory) that sits quietly in
the tray until you need it.

> **A personal project.** I built PoEx2 for my own play sessions and share it as-is, for free.
> It works for me, but expect rough edges. Bug reports and ideas are welcome in
> [Issues](https://github.com/onekill0503/poex2/issues).

This product isn't affiliated with or endorsed by Grinding Gear Games in any way.

## Getting started

1. Download the latest version from [Releases](https://github.com/onekill0503/poex2/releases):
   `poex2-<version>-setup.exe` installs it (no admin needed), or take the single `poex2-<version>-windows-x64.exe` and run it from anywhere.
   Every release is scanned on VirusTotal; the report links are at the bottom of its release notes.
2. In Path of Exile 2, set the display mode to **Windowed Fullscreen** (or Windowed).
   In exclusive Fullscreen, Windows minimizes the game when an overlay is clicked.
3. Start PoEx2, pick your league in **Settings**, and play. Close the window and it keeps
   running in the tray.

Requirements: Windows 10 or 11 and the English game client.

### macOS (experimental)

Mac builds are **on hold** until the Mac version is stable; new releases are Windows only.
The last Mac build is in [v0.4.2](https://github.com/onekill0503/poex2/releases/tag/v0.4.2)
(`poex2-0.4.2-macos.zip`, Apple Silicon and Intel). It is **experimental**: it hasn't been
tested much with the game yet, so expect things not to work. Reports from Mac players help a lot.

- Unzip and move **PoEx2.app** to Applications. The app isn't signed by Apple, so open it the
  first time with right-click > **Open** (or System Settings > Privacy & Security > Open Anyway).
- Allow PoEx2 under System Settings > Privacy & Security > **Accessibility**; it needs this to
  copy the hovered item. You may need to allow it again after an update.
- It sits in the menu bar instead of the Dock.
- Not on macOS yet: screen check (Runeshape panel, desecrated reveal, Ritual Favours), scroll click, one-click updates (the
  update banner opens the download page instead), and keeping hotkey keys from reaching the game.

## Screenshots

| | |
| --- | --- |
| ![Price check on a rare amulet](assets/screenshots/price-check.jpg) | ![Currency check with exchange rates](assets/screenshots/currency-check.jpg) |
| **Price check** (Ctrl+D): mods to search by, pseudo totals and the cheapest listings. | **Currency check**: stack value, trend and Currency Exchange rates. |
| ![Runeshape combinations priced](assets/screenshots/runeshape.jpg) | ![Desecrated reveal options](assets/screenshots/desecrated-reveal.jpg) |
| **Runeshape**: a price next to every combination (Ctrl+Shift+D). | **Desecrated reveal**: tier, lord and roll quality of each option. |
| ![Ritual Favours card](assets/screenshots/ritual.jpg) | |
| **Ritual Favours**: the items you can offer, priced. | |

## Features

### Price check (Ctrl+D)

Hover any item in your inventory or stash and press **Ctrl+D**. A card opens beside it with:

- **The price** in Exalted Orbs, or in Divine Orbs once it's worth one or more, with the
  7-day trend.
- **Automatic trade search**: the search runs as soon as the card opens and the cheapest
  listings show right there. Tick or untick mods and search again to refine it; the **Trade**
  button opens the official trade site with the same filters.
- **Pseudo totals** for rare and magic gear (total resistances, life and so on), which you can
  toggle into the search.
- **Unique variants**: stats that tell copies apart, such as Mageblood's "Legacy of ..." or
  "Allocates ...", are searched by default; duplicates count as x2.
- **Currency rates**: what a stack is worth and the current exchange rates.
- **Item info**: DPS and defences at a glance, plus quick links to poe2db and the wiki.
- **Unidentified uniques**: a list of the uniques it could be, with their prices.
- Item art and descriptions for currency and uniques.

**Ctrl+Alt+D** does the same with the game's advanced item text (mod tiers) and also searches
the trade site.

### Screen check (Ctrl+Shift+D)

For lists you can't copy with Ctrl+C: the **Runeshape Combinations** panel, the desecrated
reveal and the Ritual **Favours** card. One key press reads the screen once and puts a price
next to every item it recognises. Currency, omens and uniques are matched from their icons and
priced from poe.ninja; gear without unique art isn't recognised, so hover it and press Ctrl+D.
With the Runeshape panel open, only the panel is read, so loot on the ground is ignored.

Prices marked **~** in amber come from a thin market with few trades: treat them as a rough
guide.

Needs Windows' English text recognition (OCR). If it's missing, PoEx2 tells you how to add it
in Windows Settings.

### Desecrated reveal helper

Press the same key on the desecrated mod reveal screen to see a card for each option: its tier,
prefix or suffix, which lord it belongs to, how good the roll is, and the chance of it being
offered. Price-check the item once first (Ctrl+D) so PoEx2 knows its base and item level.

### Waystone check (Ctrl+Alt+W)

Hover a waystone and press **Ctrl+Alt+W** to see its tier, area level and which mods are
dangerous for your build. Reflect and "cannot regenerate" are flagged by default; mark any mod
as danger, warning or good for you on the **Waystones** page.

### Market pages

- **Currency**: every currency and unique with prices, search, categories, sorting and a 7-day
  chart. The **Flip** tab shows the in-game Currency Exchange's hourly buy and sell ranges and
  filters for pairs where a flip leaves a profit.
- **Invest**: ideas for parking your currency in items that hold their value, to protect it
  from inflation.
- **Regex**: build stash and vendor search strings by clicking mods (waystones, vendors,
  tablets, relics), then paste them into the game's search box.

### Timer and scroll click

- **Timer** (Ctrl+Alt+T): a stopwatch pill at the top of the game. Left-click to start/pause,
  right-click to reset.
- **Scroll click** (Windows): hold Ctrl and turn the mouse wheel for one Ctrl+click per wheel
  step, to move items to and from the stash fast. Turn it off in Settings > Hotkeys.

### Chat hotkeys

Bind keys to chat messages, such as **F5** for `/hideout` (set up by default), or a quick
reply to the last whisper. They only work while the game is in front, so F5 stays free in other
apps.

### Updates

PoEx2 checks for new versions and shows a banner when one is out. One click downloads it,
checks it isn't corrupted, and restarts into the new version.

## Hotkeys

| Key | What it does |
| --- | --- |
| Ctrl+D | Price check the item under the cursor |
| Ctrl+Alt+D | Price check with the advanced item text |
| Ctrl+Shift+D | Screen check (Runeshape panel, desecrated reveal, Ritual Favours) |
| Ctrl+Alt+W | Waystone check |
| Ctrl+Alt+T | Start/pause the timer pill at the top of the game; click it to start/pause, right-click to reset |
| Shift+Space | Open PoEx2 inside the overlay, over the game (Windowed Fullscreen); Shift+Space again, Esc or a click on the game closes it |
| Ctrl+Shift+R | Open the Regex page |
| Ctrl+Scroll | Windows: each wheel step is one Ctrl+click (move items to/from stash fast); toggle in Settings > Hotkeys |
| F5 | `/hideout` |
| Esc or click elsewhere | Close the card |

Change any of them in **Settings**.

## Playing by the rules

PoEx2 follows Grinding Gear Games' rules for third-party tools:

- One key press does one thing. Nothing runs on a timer or repeats on its own.
- The price check sends one copy command to the game, the same as pressing Ctrl+C yourself.
- A chat hotkey sends one message per key press.
- The screen check takes one screenshot per key press. It stays in memory for that check only:
  it is never saved or sent anywhere.
- PoEx2 never reads the game's memory or changes game files.

## Where prices come from

Prices come from [poe.ninja](https://poe.ninja) (with [poe2scout](https://poe2scout.com) for
items poe.ninja doesn't list) and are refreshed every few minutes through PoEx2's own price
service. Exchange rates come from the official trade data. When your league ends, PoEx2
switches to the current league on its own and tells you.

## Privacy

PoEx2 has no account and no tracking. It only talks to the price service, the official trade
site (when you press Search), and GitHub (update checks, which you can turn off in Settings >
About).

## For developers

Building from source, configuration files and the release process are described in
[DEVELOPMENT.md](DEVELOPMENT.md).

## License

MIT, see [LICENSE](LICENSE). Third-party data and attributions are listed in [NOTICE](NOTICE).
