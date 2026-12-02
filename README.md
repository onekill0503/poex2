# PoEx2

Native Rust (egui, no webview) price-check overlay for Path of Exile 2 on Windows.
Phase 1 is a proof of concept: it copies the item under the cursor and shows the raw text in a panel.

This product isn't affiliated with or endorsed by Grinding Gear Games in any way.

## Build and run (Windows)

```
cargo run --release
```

Cross-check from another OS: `cargo check --target x86_64-pc-windows-gnu`.

## Requirements

- Path of Exile 2 must run in **windowed fullscreen** (or windowed). Exclusive fullscreen hides the overlay.
- The game window title must be exactly `Path of Exile 2`.
- English client.

## Usage

| Key | Action |
| --- | --- |
| Ctrl+D | Price check: sends Ctrl+C to the game |
| Ctrl+Alt+D | Advanced: sends Ctrl+Alt+C to the game |
| Ctrl+Shift+R | Open or close the Regex window (stash / vendor search strings) |
| Esc, click outside the panel, or return to the game | Close the panel |

Hotkeys work only while the game is the foreground window. One key press sends one copy command; nothing is automated.
The previous clipboard text is restored after the copy (images and files in the clipboard are not preserved).

## Config

Optional `config.toml` next to the exe, or `%APPDATA%\poex2\config.toml`. Missing file means defaults.

```toml
league = "Standard"
price_check_hotkey = "ctrl+d"
advanced_hotkey = "ctrl+alt+d"
regex_hotkey = "ctrl+shift+r"
```

## Regex window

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

## License

MIT OR Apache-2.0, see `LICENSE-MIT` and `LICENSE-APACHE`. See `NOTICE` for attribution.
