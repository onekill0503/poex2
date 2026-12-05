<p align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/logo/poex2-symbol-hero.png"><img src="assets/logo/poex2-symbol-black.png" alt="PoEx2 logo" height="140"></picture></p>

# PoEx2

Native Rust (egui, no webview) price-check overlay for Path of Exile 2 on Windows.
Phase 1 is a proof of concept: it copies the item under the cursor and shows the raw text in a panel.

This product isn't affiliated with or endorsed by Grinding Gear Games in any way.

## Build and run (Windows)

```
cargo run --release
```

Cross-check from another OS: `cargo check --target x86_64-pc-windows-gnu`.

Packaging: the exe is self-contained (icons and data are embedded); see "Build & release".

The Windows exe icon is `assets/logo/poex2.ico`; it is to be embedded later with `winresource` or `embed-resource`. The window icon is already set from `assets/logo/poex2-256.png`.

## Requirements

- Path of Exile 2 must run in **windowed fullscreen** (or windowed). Exclusive fullscreen hides the overlay.
- The game window title must be exactly `Path of Exile 2`.
- English client.

## Usage

| Key | Action |
| --- | --- |
| Ctrl+D | Price check: sends Ctrl+C to the game |
| Ctrl+Alt+D | Advanced: sends Ctrl+Alt+C to the game |
| Ctrl+Shift+R | Bring the main window forward on the Regex page (stash / vendor search strings) |
| Ctrl+Shift+D | Screen price check (see below) |
| Esc, click outside the panel, or return to the game | Close the panel |

Hotkeys work only while the game is the foreground window. One key press sends one copy command; nothing is automated.
The previous clipboard text is restored after the copy (images and files in the clipboard are not preserved).

## Screen price check

Some in-game lists can't be copied with Ctrl+C, such as the Runeshape Combinations panel. Press
Ctrl+Shift+D while the game is in front and PoEx2 reads the screen **once**: it captures the game
window one time for that key press, runs the Windows built-in text recognition (OCR) on it, and
shows a price beside every line that names a priced item ("6x Armourer's Scrap" counts the
quantity). Lines it can't match get nothing. Esc, a click anywhere, or leaving the game closes it.

- One key press, one capture. No timer, no repeat, and nothing is sent to the game.
- The captured image is only held in memory for the OCR call. It is never saved or sent anywhere;
  only the recognised text is used, and only to look up prices from the price snapshot.
- Needs the English OCR language: Windows Settings > Time & language > Language & region, add
  English (United States) or install "Optical character recognition" in its language options.

### Desecrated reveal

The same key on the desecrated reveal screen (three unrevealed-mod options) shows a card beside
each option: tier within its mod ladder and the level it needs, prefix or suffix, the lord
(Kurgal, Amanamu, Ulaman) or "Regular", the roll against its range, and an estimated chance of
being among the three offered. The chance needs the item's base and item level, so price-check
the item once first (Ctrl+D); PoEx2 remembers the last checked item. Toggle omens in the bar at
the top to narrow the pool (lords, prefixes only, suffixes only). Chances are estimates: the
exact draw rules aren't published, and they cover desecrated mods only. Mod data comes from
RePoE-fork (see `data/README` and `NOTICE`).

## Main window

PoEx2 opens a window with its own title bar and three pages: **Prices** (the price snapshot,
split into Currency and Uniques: search, category chips, sortable columns, and a detail pane with
a 7-day chart for the selected row), **Regex** and **Settings** (league, hotkeys, about). The price
panel itself only appears in the overlay, on the price-check hotkey.

Closing the window hides it to the tray; the overlay and hotkeys keep running. Click the tray icon
to bring the window back; its menu opens Regex or Settings directly, or quits PoEx2. The first
close shows a one-time note about this (remembered as `tray_hint_shown` in config.toml).

Dev on macOS/Linux (or `--mock` on Windows): the window runs on mock data, and the sidebar's Dev
section opens the price panel for sample items as the hotkey would. "Desecrated reveal"
(`POEX2_VIEW=reveal`, background from `POEX2_SCREEN_BG`) shows the reveal cards for a fixed OCR
result and an iLvl 70 Arcane Raiment. Its "Screen check" entry shows
the screen-check chips for a fixed OCR result; set `POEX2_SCREEN_BG=<png>` to draw them over a
capture of the Runeshape Combinations panel.

## Config

Optional `config.toml` next to the exe, or `%APPDATA%\poex2\config.toml`. Missing file means defaults.
The Settings page writes the same file; changes apply when you save.

```toml
league = "Standard"
price_check_hotkey = "ctrl+d"
advanced_hotkey = "ctrl+alt+d"
regex_hotkey = "ctrl+shift+r"
screen_check_hotkey = "ctrl+shift+d"
waystone_hotkey = "ctrl+alt+w"
```

## Regex page

Pick mods per category (Waystone, Vendor, Tablet, Relic): click a row once to want it, again to
avoid it, a third time to clear it. Rows with a number take a minimum ("≥ 70"). Copy puts the
string on the clipboard; paste it into the game's search box yourself. Nothing is typed into the
game. Presets are saved to `%APPDATA%\poex2\regex_presets.json`; right-click a preset to rename or
delete it.

## Measuring idle memory

Start the app, focus the game once, wait a minute, then:

```
Get-Process poex2 | select PM,WS
```

or use Task Manager, Details tab, column "Memory (private working set)". Target: under 100 MB.

## Build & release

The release is ONE self-contained exe: item icons, parser data and reveal data are embedded, and
the MSVC build links the C runtime statically (`.cargo/config.toml`).

- Windows: `cargo build --release --target x86_64-pc-windows-msvc`, output
  `target\x86_64-pc-windows-msvc\release\poex2.exe`.
- macOS/Linux cross-build: `rustup target add x86_64-pc-windows-gnu`, install mingw-w64
  (`brew install mingw-w64`), then `cargo build --release --target x86_64-pc-windows-gnu`, output
  `target/x86_64-pc-windows-gnu/release/poex2.exe`. The icon and version info are embedded by
  `build.rs` through `windres`; set `WINDRES=<path to x86_64-w64-mingw32-windres>` if it is not on `PATH`.
- After a game patch, files placed in `data/` next to the exe (`items.ndjson`, `stats.ndjson`,
  `mods.json`, `bases.json`) override the embedded copies, file by file; missing ones fall back to
  the embedded data.

`packaging\package.ps1` (or `packaging/package.sh` when cross-building) writes
`dist/poex2-<version>-windows-x64.exe` and a small `.zip` (exe, licenses, NOTICE, README).
Installer (needs [Inno Setup 6](https://jrsoftware.org/isinfo.php)): after the script above,
`iscc /DAppVersion=<version> packaging\poex2.iss` writes `dist\poex2-<version>-setup.exe`
(per-user install, no admin; `%APPDATA%\poex2` is kept on uninstall).

CI: pushing a tag `v*` runs `.github/workflows/release.yml` (tests, MSVC build, exe, zip, installer) and
attaches the files to the GitHub release. `ci.yml` runs clippy and tests on every push and PR.

The shared `poex2-types` crate lives in the separate service repo and is used as `../service/types`,
so clone both repos side by side. CI checks the service repo out next to this one: set the repository
variable `SERVICE_REPO` (`owner/name`) and, if that repo is private, a secret `SERVICE_REPO_TOKEN`
(fine-grained token with read access to its contents).

## License

MIT OR Apache-2.0, see `LICENSE-MIT` and `LICENSE-APACHE`. See `NOTICE` for attribution.
