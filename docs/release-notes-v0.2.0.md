# Arduino Ride v0.2.0 — Quick Setup + Import Everything from Arduino IDE

This release adds a one-click Windows setup, full configuration/library/core import from the original Arduino IDE, and the choice to keep both IDEs or uninstall the original IDE while keeping all user data.

## Quick setup (recommended)

Download **`ArduinoRide-Setup.exe`** (self-contained, ~54 MB) and double-click it.

1. It detects your existing Arduino IDE 2.x / 1.x configuration, sketchbook, libraries, cores and board packages.
2. Press Enter to import everything (settings, last board/port/programmer, recent sketches, Additional Boards Manager URLs, serial defaults) — libraries, cores and board packages are reused in place from the same folders, with no copying or duplication.
3. Choose **Keep both IDEs** (default) or **Uninstall the original Arduino IDE after importing**. Choosing uninstall runs the original IDE's uninstaller (or removes its portable app folder) and **never deletes your sketchbook, libraries, cores, board packages or `.arduinoIDE` config**.
4. Arduino Ride is installed to `%LOCALAPPDATA%\Programs\Arduino Ride` with Desktop and Start Menu shortcuts, an Apps & Features uninstall entry, bundled `arduino-cli 1.6.0`, and 15 bundled examples. It launches straight into your most recent imported sketch.

Unattended/scripted setup is supported:

```
ArduinoRide-Setup.exe --silent --install-dir "D:\Apps\Arduino Ride" --keep-both --no-launch
ArduinoRide-Setup.exe --silent --uninstall-original --no-shell-integration
```

Run `ArduinoRide-Setup.exe --help` for all options. The uninstaller for Arduino Ride itself removes only the Arduino Ride app, shortcuts and registry entry.

## Import from the original IDE inside the app

On first launch with an existing Arduino setup, Arduino Ride automatically shows the **Set up Arduino Ride** wizard. It is also always available from **File → Import Settings and Libraries from Arduino IDE...**.

What is imported:

- **Arduino IDE 2.x preferences** (`~/.arduinoIDE/settings.json`, JSONC accepted): theme, editor font size, zoom/interface scale, compile verbose, warning level, upload verbose/verify/auto-verify, sketchbook options, serial baud/autoscroll/timestamps (including `pluggable-monitor-settings.json`).
- **Arduino IDE 1.x preferences** (`preferences.txt`): sketchbook path, last board, port, programmer, verification/verbose options, warning level, editor font size, Additional Boards Manager URLs.
- **Recent sketches** (`recent-sketches.json` / `recentworkspace.json`, decoding `file://` URIs and validating sketches).
- **CLI configuration** (`arduino-cli.yaml` from `.arduinoIDE` or standard Arduino15): all Additional Boards Manager URLs and `directories.data`, `directories.user`, `directories.builtin.libraries`.
- **Every library and core on disk** stays usable: Arduino Ride points its managed `arduino-cli.yaml` at the same sketchbook, user `libraries`, built-in libraries and `Arduino15` data directory, so all user libraries, platform/platform-built-in libraries, installed cores, tools and board packages work immediately.

![Arduino Ride setup and import wizard](https://raw.githubusercontent.com/Therecalloftheonion/Arduino-ride/main/docs/screenshots/setup-import.png)

## Downloads

| Asset | Description |
|---|---|
| `ArduinoRide-Setup.exe` | Self-contained Windows x64 setup: installs app + CLI + examples, imports from Arduino IDE, optional uninstall of original IDE, shortcuts and uninstaller |
| `arduino-ride-windows-x64.zip` | Portable bundle: `arduino-ride.exe`, bundled `arduino-cli.exe`, examples and docs |
| `arduino-ride.exe` | Standalone app executable (needs `arduino-cli.exe` on PATH or beside it) |
| `SHA256SUMS.txt` | SHA-256 checksums for all assets |

Source code archives (zip/tar.gz) are generated automatically by GitHub for the `v0.2.0` tag.

## Under the hood

- Native Rust desktop IDE (`eframe`/`egui`): ~14x faster UI startup and ~10x less private memory than the upstream Electron IDE in the included benchmark; ~52 MB bundle vs ~730 MB extracted upstream. Compile/upload uses the same `arduino-cli`/`avr-gcc` toolchain.
- New migration module (`src/migrate.rs`) with 10 additional unit tests (76 offline unit tests total) covering IDE 2.x settings, JSONC, CLI YAML, IDE 1.x preferences, recent sketch URI decoding, library/core/sketch inventory, portable IDE uninstall safety, and CLI config sync.
- Verified setup flows: silent and interactive setup, portable uninstall (keeps user data), installed app launch with imported settings/libraries, Arduino Ride uninstaller script.

## Notes

- Uninstalling the original Arduino IDE only removes its application (through its exported uninstaller or, for a portable copy, its app folder containing `Arduino IDE.exe`). User data locations (`Documents\Arduino`, `%LOCALAPPDATA%\Arduino15`, `~/.arduinoIDE`) are preserved.
- The importer carries over every preference that has an equivalent in Arduino Ride plus all user data. Theia-internal workspace storage, keymaps/snippets, hardware debugger backends, Arduino Cloud/account sessions and the language server are not part of Arduino Ride.
- Arduino is a trademark of Arduino SA. This is an independent rewrite and is not affiliated with or endorsed by Arduino SA. License: AGPL-3.0-or-later.
