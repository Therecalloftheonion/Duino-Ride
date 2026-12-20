# Arduino Ride

A native **Rust** rewrite of the [Arduino IDE 2.x](https://github.com/arduino/arduino-ide), built as a single desktop application with [`eframe`/`egui`](https://github.com/emilk/egui). It keeps the Arduino IDE 2.x workflow and look — teal toolbar, Sketchbook tree, Boards Manager, Library Manager, syntax-highlighted editor, Output/Problems dock, Serial Monitor, Serial Plotter and notifications — while compiling and uploading real sketches through the official `arduino-cli`.

> Independent project; not affiliated with or endorsed by Arduino SA. Licensed under AGPL-3.0-or-later, like the upstream IDE.

![Arduino Ride — dark theme](docs/screenshots/dark-editor.png)

## Highlights

- **Real toolchain, not a mock**: Verify/Compile, Upload, Upload Using Programmer, Export Compiled Binary, Burn Bootloader, Archive Sketch, core/library install/remove/update all invoke `arduino-cli`. Bundled `arduino-cli 1.6.0` for Windows in `tools/arduino-cli/`.
- **Arduino IDE 2.x layout**: menu bar (File, Edit, Sketch, Tools, Help), icon toolbar with board selector, activity bar, resizable Sketchbook/Boards/Library/Debug/Search panels, tabbed editor, resizable Output dock, status bar, toasts and modal dialogs.
- **Code editor**: C++/Arduino, JSON and Markdown highlighting; line numbers; compiler error/warning gutter markers; click-to-jump from Problems; find & replace with highlighting and keyboard navigation; programmatic undo/redo integration; line comment toggling; indent/unindent; Auto Format; per-tab undo history.
- **Board & port handling**: auto-selects a detected supported board, lists installed boards grouped by platform, reads board configuration options from `arduino-cli board details` (e.g. Arduino Nano `Processor: ATmega328P / Old Bootloader / ATmega168`), passes them to compile/upload, and remembers the selection.
- **Sketchbook & examples**: nested sketchbook discovery, unnamed daily sketches (`sketch_<mon><day>`), Save As from temporary sketches, nested `examples/` shipped in the repo, plus examples discovered from installed platform libraries and user libraries (copied to a scratch folder before editing, just like the real IDE).
- **Boards Manager**: all cores from `core search` merged with `core list`; install/update/downgrade/remove; version picker; update indexes.
- **Library Manager**: installed libraries view, debounced CLI search, version picker, install/update/remove, Add `.ZIP` Library, Sketch → Include Library inserts `#include <...>`.
- **Serial Monitor & Plotter**: both run over the same `arduino-cli monitor` stream. Monitor supports baud rate, line endings, autoscroll, timestamps, clear/copy, and sending lines. Plotter parses whitespace/comma separated numbers and optional `label:value` pairs into multi-channel auto-scaled curves.
- **Preferences**: light/dark/system theme, interface scale, editor font size, line numbers, sketchbook location, verbose compile/upload, warning level, auto-verify/verify-after-upload, default serial settings, CLI path, Additional Boards Manager URLs. Persisted to `settings.json`.
- **One-click setup + full import from the original Arduino IDE**: `ArduinoRide-Setup.exe` installs the app, bundled CLI, examples, shortcuts and uninstall entry; detects Arduino IDE 2.x and 1.x setups; imports every supported preference, last board/port/programmer, recent sketches, Additional Boards Manager URLs, and reuses the same sketchbook, libraries, built-in libraries, cores and board packages (no copying). Choose **Keep both IDEs** or **Uninstall the original Arduino IDE** (only its application; sketchbook, libraries and cores are never deleted). The same wizard opens automatically on first launch and from **File → Import Settings and Libraries from Arduino IDE...**.
- **Quality**: 99 offline unit tests plus 9 real-CLI integration tests (compile success, compiler diagnostics with line numbers, library search, archive, upload failure parsing, and simulated GPIO/PWM/ADC/Serial/USB-Serial plus OLED/LCD screen capture through the MCP server).
- **AI MCP hardware simulator**: `ArduinoRide-MCP.exe` exposes a local Model Context Protocol server so AI agents can compile and run real AVR sketches, **see simulated screens** (SSD1306/SH1106 OLEDs and HD44780 I2C LCDs as PNG images + text), **inject inputs** (buttons, potentiometers/analog sensors, Serial RX, with millisecond-scheduled events) and **observe outputs** (Serial, GPIO, PWM, displays) — across Uno/Nano/Pro Mini, Mega 2560, Leonardo/Micro. Full guide: [docs/mcp.md](docs/mcp.md).

The welcome screen in the light theme (recent sketches, bundled examples and quick actions):

![Welcome screen — light theme](docs/screenshots/welcome-light.png)

| Boards Manager | Library Manager |
|---|---|
| ![Boards Manager](docs/screenshots/boards-manager.png) | ![Library Manager](docs/screenshots/library-manager.png) |

| Serial Plotter | Compile errors & Problems |
|---|---|
| ![Serial Plotter](docs/screenshots/serial-plotter.png) | ![Compiler errors](docs/screenshots/compile-errors.png) |

| Serial Monitor | Preferences |
|---|---|
| ![Serial Monitor](docs/screenshots/serial-monitor.png) | ![Preferences](docs/screenshots/preferences.png) |

## Quick setup and import from Arduino IDE

The easiest install is **[ArduinoRide-Setup.exe](dist/ArduinoRide-Setup.exe)** (self-contained, 56.8 MB). Double-click it, press Enter a few times, and you get:

1. Arduino Ride + `ArduinoRide-MCP.exe` AI simulator + bundled `arduino-cli.exe` + bundled examples installed to `%LOCALAPPDATA%\Programs\Arduino Ride` (with `docs\mcp.md`)
2. Desktop and Start Menu shortcuts, plus an **Apps & Features** uninstall entry (the uninstaller removes only Arduino Ride and never touches your sketchbook, libraries or cores)
3. Everything importable from the original Arduino IDE:
   - **Preferences** from Arduino IDE 2.x (`settings.json`, JSONC allowed): theme, editor font size, zoom scale, compile verbose, warnings level, upload verbose/verify/auto-verify, sketchbook options, serial baud/autoscroll/timestamps (including `pluggable-monitor-settings.json`)
   - **Preferences** from Arduino IDE 1.x (`preferences.txt`): sketchbook path, last board (`board`), port, programmer, verification/verbose options, warning level, editor font size, Additional Boards Manager URLs
   - **Recent sketches** (`recent-sketches.json` / `recentworkspace.json`, `file://` URIs decoded and validated) and the most recent sketch opened automatically
   - **Additional Boards Manager URLs** and **Arduino CLI directories** (`arduino-cli.yaml` from `.arduinoIDE` or the standard Arduino15 config), including `directories.data`, `directories.user` and `directories.builtin.libraries`
   - **All libraries and cores in place**: Arduino Ride points its managed `arduino-cli.yaml` at the same sketchbook, user libraries, built-in libraries and `Arduino15` data directory, so every installed core, board package, platform library and user library is immediately available with zero copying
4. **Your choice after import**:
   - **Keep both IDEs** — Arduino IDE and Arduino Ride coexist and share the same sketchbook/libraries/cores
   - **Uninstall the original Arduino IDE** — runs the registered original IDE uninstaller (or removes a portable app folder); imported settings and all user data are kept

The same wizard appears automatically on first launch when an existing Arduino setup is detected, and is always available from **File → Import Settings and Libraries from Arduino IDE...**.

![Arduino Ride setup / import wizard](docs/screenshots/setup-import.png)

Command-line options for `ArduinoRide-Setup.exe`:

```
ArduinoRide-Setup.exe [--silent] [--install-dir <DIR>] [--import|--no-import]
                      [--keep-both|--uninstall-original] [--original-ide-path <DIR>]
                      [--no-shell-integration] [--launch|--no-launch]
```

## Download (Windows x64)

Prebuilt from the current release build (also attached to [GitHub Releases](https://github.com/Therecalloftheonion/Arduino-ride/releases)):

- **[ArduinoRide-Setup.exe](dist/ArduinoRide-Setup.exe)** (56.8 MB) — recommended quick setup: installs the app, the AI MCP simulator (`arduino-ride-mcp.exe` + `docs\mcp.md`), imports from Arduino IDE, optionally uninstalls the original IDE, creates shortcuts. Self-contained (app + MCP server + CLI + examples embedded).
- **[ArduinoRide-MCP.exe](dist/ArduinoRide-MCP.exe)** (3.1 MB) — standalone AI simulator MCP server (stdio); uses the bundled `arduino-cli` next to the app or one on `PATH` / `--cli`. The setup and portable zip already include it.
- **[arduino-ride-windows-x64.zip](dist/arduino-ride-windows-x64.zip)** (27.4 MB) — portable bundle: `arduino-ride.exe`, `ArduinoRide-MCP.exe`, `arduino-cli.exe`, bundled examples and docs. Extract and run `arduino-ride.exe`; import and the MCP server are available immediately.
- [arduino-ride.exe](dist/arduino-ride.exe) (12.9 MB) — standalone IDE executable; put `arduino-cli.exe` on `PATH` or next to it, or use the copy in `tools/arduino-cli/`.
- [SHA256SUMS.txt](dist/SHA256SUMS.txt) — checksums for the four downloads above.

## AI MCP hardware simulator

`ArduinoRide-MCP.exe` is a local **Model Context Protocol** server (stdio) bundled with Arduino Ride: it compiles real sketches with `arduino-cli` and runs the resulting AVR firmware on an emulated MCU so an AI agent can interact with virtual hardware.

- **Tools (13)**: `arduino_ride_info`, `arduino_compile`, `sim_start`, `sim_run`, `sim_set_pin`, `sim_set_analog`, `sim_serial_send`, `sim_screenshot`, `sim_get_state`, `sim_get_serial`, `sim_attach_display`, `sim_reset`, `sim_stop`.
- **See the screen**: `sim_screenshot` renders the simulated display to PNG (returned as MCP image content) plus metadata — SSD1306 128x64/128x32 (auto-detected on I2C 0x3C/0x3D), SH1106 (explicit), and HD44780 16x2/20x4 LCDs on PCF8574 backpacks (with the visible text rows). Verified with Adafruit SSD1306, U8g2 and LiquidCrystal_I2C.
- **Simulate inputs**: digital pins (`INPUT`/`INPUT_PULLUP` buttons/switches), analog pins (`A0`…, 0–1023 or 0–5 V), Serial RX text — either persistently or as `events` scheduled at exact milliseconds inside `sim_run` (press, release, turn a pot, send a command).
- **Observe outputs**: Serial (UART and Leonardo/Micro USB CDC), driven GPIO levels and transitions, PWM duty (`analogWrite`), injected input state, display summaries, PC/fault/stop reason and edge counts.
- **Boards**: Arduino Uno, Nano, Pro Mini (ATmega328P), Mega 2560 (ATmega2560), Leonardo and Micro (ATmega32U4, including USB Serial); ATtiny85 via third-party cores is accepted by the board layer.
- **Setup**: add `"command": "C:\\Users\\<you>\\AppData\\Local\\Programs\\Arduino Ride\\arduino-ride-mcp.exe", "args": []` to your MCP client, or run `arduino-ride-mcp.exe --print-config` for a ready-to-paste JSON entry. The server reuses Arduino Ride's settings and managed `arduino-cli.yaml`, so imported libraries, cores, sketchbook and board URLs work immediately.

| Simulated SSD1306 OLED (U8g2) | Simulated HD44780 16x2 LCD (LiquidCrystal_I2C) |
|---|---|
| ![Simulated OLED](docs/screenshots/sim-oled.png) | ![Simulated LCD](docs/screenshots/sim-lcd-16x2.png) |

The complete tool reference, client configurations, supported hardware, timing notes and troubleshooting are in **[docs/mcp.md](docs/mcp.md)**.

## Build & run

Requirements: Rust **1.95+** and a C/C++ linker (MSVC Build Tools on Windows, or MinGW-w64; `libxcb`/`libxkbcommon`/OpenGL development packages on Linux).

```powershell
cargo build --release
cargo run --release
# or open a sketch directly:
cargo run --release -- "C:\Users\me\Documents\Arduino\Blink"
# build / try the AI MCP simulator (stdio JSON-RPC; see docs/mcp.md):
cargo build --release --bin arduino-ride-mcp
.\target\release\arduino-ride-mcp.exe --print-config
```

On Windows the project supports both toolchains:

- **MSVC (recommended):** `cargo +stable-x86_64-pc-windows-msvc build --release`
- **GNU:** if `dlltool.exe: program not found` appears, prepend the MinGW `bin` directory to `PATH` for the build shell (a too-long/crowded `PATH` can hide `dlltool.exe` from rustc's raw-dylib linker step):
  ```powershell
  $env:PATH = "C:\path\to\mingw64\bin;$env:PATH"
  cargo build --release
  ```

Run `scripts/integration-test.ps1` to download Arduino CLI into a temp folder, install the `arduino:avr` core and the test libraries (Adafruit SSD1306, LiquidCrystal I2C) there, and run the real-CLI and simulator/MCP integration tests. Run `scripts/package-release.ps1` to rebuild the app, the AI MCP server, the self-contained `ArduinoRide-Setup.exe`, the portable zip and `SHA256SUMS.txt` in `dist/`.

### Arduino CLI

Arduino Ride looks for `arduino-cli` in this order:

1. **Preferences → CLI path** (if set)
2. `ARDUINO_CLI_PATH`
3. `tools/arduino-cli/arduino-cli(.exe)` next to the executable or in the repository root (the Windows binary v1.6.0 is bundled here)
4. common Arduino IDE / Arduino CLI install locations, then `PATH`

Bundled examples are found in `resources/examples` or `examples` next to the executable / repository root, or via `ARDUINO_RIDE_EXAMPLES_DIR`.

If you are not on Windows, run `scripts/download-cli.ps1` or install Arduino CLI 1.6+ and point Preferences at it. Cores and libraries live in the normal Arduino directories (`%LOCALAPPDATA%\Arduino15` and `Documents\Arduino` by default). Arduino Ride manages its own `arduino-cli.yaml` in its config directory so it can set `locale: en`, sync the sketchbook directory and store Additional Boards Manager URLs; the About dialog shows the exact config and settings paths.

First run without any installed core: open **Boards Manager** (board icon) and install **Arduino AVR Boards**, or run `arduino-cli core install arduino:avr`.

## Keyboard shortcuts

| Action | Shortcut |
|---|---|
| New Sketch / Open | `Ctrl+N` / `Ctrl+O` |
| Save / Save As | `Ctrl+S` / `Ctrl+Shift+S` |
| Close sketch | `Ctrl+W` |
| Verify/Compile / Clean verify | `Ctrl+R` / `Ctrl+Shift+R` |
| Upload / Upload using programmer | `Ctrl+U` / `Ctrl+Shift+U` |
| Export compiled binary | `Ctrl+Alt+S` |
| Find / Replace | `Ctrl+F` / `Ctrl+H` |
| Find next / previous | `F3` / `Shift+F3` (also `Ctrl+G` / `Ctrl+Shift+G`, `Enter` in find box) |
| Toggle line comment | `Ctrl+/` |
| Auto Format | `Ctrl+T` |
| Serial Monitor / Serial Plotter | `Ctrl+Shift+M` / `Ctrl+Shift+L` |
| Library Manager / Boards Manager | `Ctrl+Shift+I` / `Ctrl+Shift+B` |
| Search in sketch | `Ctrl+Shift+F` |
| Preferences | `Ctrl+,` |
| Quit | `Ctrl+Q` |
| Screenshot (current frame → `<config>/screenshots`) | `F12` |

## Project layout

```
src/
  main.rs              eframe entry point, window + procedural app icon
  lib.rs
  model.rs             Boards, ports, cores, libraries, diagnostics, compile/upload outcomes
  cli.rs               Typed arduino-cli wrapper, JSON parsers, config writer, CLI discovery
  sketches.rs          Sketchbook scanning, sketch lifecycle, file ops, example discovery
  examples.rs          Built-in / platform-library / user-library examples catalog
  settings.rs          Persistent settings with clamping and defaults
  syntax.rs            Stateful C++/Arduino, JSON and Markdown tokenizer
  format.rs            Safe indent-only Arduino Auto Format
  migrate.rs           Arduino IDE 1.x/2.x import discovery, JSONC/YAML/URI parsers, uninstall
  mcp.rs               MCP server: JSON-RPC methods, 13 tool schemas, tool dispatch, image results
  sim/                 AVR hardware simulator + session manager
    board.rs           Supported boards, Arduino-pin to emulator-pin tables, analog channels
    bus.rs             Virtual I2C bus, SSD1306/HD44780 auto-detection, explicit display attach
    display/           SSD1306/SH1106 OLED model, HD44780+PCF8574 LCD model, 5x7 font, PNG encoder
    session.rs         Compile/load firmware, batched run loop, timed inputs, outputs, Serial, screenshots
  bin/mcp.rs           arduino-ride-mcp.exe entry point (stdio transport, --print-config)
  bin/setup.rs         Self-contained ArduinoRide-Setup.exe installer/importer/uninstaller chooser
  app/
    mod.rs             App struct + eframe::App glue
    controller.rs      Startup, background jobs, events, commands, serial, shortcuts, screenshots
    state.rs           UI-facing state types and worker events
    theme.rs           Light/dark palettes derived from Arduino IDE 2.x colour tokens + egui style
    fonts.rs           Bundled Open Sans + JetBrains Mono
    icons.rs           Vector-painted icon set (no icon font)
    widgets.rs         Themed buttons, fields, chips, pills
    ui.rs              Root panel layout + status bar
    menu.rs            File / Edit / Sketch / Tools / Help menus and board selector menus
    toolbar.rs         Icon toolbar + board selector dropdown
    sidebar.rs         Activity bar + Sketchbook, Boards, Library, Debug, Search panels
    workspace.rs       Editor tabs, find/replace bar, welcome screen
    editor.rs          Editor widget, line numbers, gutter markers, search highlighting, edit helpers
    bottom.rs          Output, Problems, Serial Monitor, Serial Plotter
    dialogs.rs         Preferences, Boards & Port, Setup/Import wizard, About, Input, Confirm, Unsaved, toasts
examples/              15 bundled built-in example sketches (01.Basics … 04.Communication)
docs/mcp.md            AI simulator / MCP server guide, tool reference and client setup
docs/screenshots/      README screenshots + simulated OLED/LCD captures (sim-*.png)
dist/                  ArduinoRide-Setup.exe, ArduinoRide-MCP.exe, arduino-ride-windows-x64.zip, arduino-ride.exe, SHA256SUMS.txt
assets/fonts/          Open Sans (OFL) and JetBrains Mono (OFL) + license texts
third_party/litz-avr/  Vendored litz-avr 0.17.0 AVR core (Apache-2.0) + NOTICE.md with local fixes
tools/arduino-cli/     Bundled Windows arduino-cli 1.6.0 + notice
scripts/               download-cli.ps1, integration-test.ps1, benchmark.ps1, package-release.ps1, publish-release.ps1
tests/cli_integration.rs, tests/sim_integration.rs
benchmark-results.json  Raw samples from the latest head-to-head benchmark run
```

Background work (compiling, uploading, CLI queries, installs, board details) runs on worker threads and reports back through an `mpsc` channel; the UI never blocks on a build. Toolchain operations are serialized in the UI (Verify/Upload are disabled while one is running, per-component installs are disabled while that component is busy).

## Configuration & environment variables

All paths can be overridden for portable setups/tests:

| Variable | Meaning |
|---|---|
| `ARDUINO_RIDE_CONFIG_DIR` | Root for `settings.json`, managed `arduino-cli.yaml`, `build/`, `sim-build/`, `screenshots/` |
| `ARDUINO_CLI_PATH` | Explicit `arduino-cli` binary |
| `ARDUINO_RIDE_CLI_CONFIG` | Use an existing CLI YAML config instead of the managed one (not rewritten) |
| `ARDUINO_RIDE_MCP_WORKSPACE` | Base folder for relative paths in MCP tool calls (`--workspace`) |
| `ARDUINO_RIDE_MCP_CLI_CONFIG_DIR` | `arduino-cli --config-dir` override for the MCP server |
| `ARDUINO_RIDE_MCP_CLI_CONFIG` | `arduino-cli --config-file` override for the MCP server |
| `ARDUINO_RIDE_EXAMPLES_DIR` | Override the bundled examples folder |
| `ARDUINO_RIDE_DEMO_SERIAL=1` | Developer/demo stream: feeds simulated `temp:…, hum:…` samples to the monitor/plotter when no board is attached |
| `ARDUINO_RIDE_SCREENSHOT_ON_START=<png>` | Capture the first frame to a PNG and exit (UI smoke tests/docs) |
| `ARDUINO_RIDE_HIDE_SHOT_TOAST=1` | Do not show the “Screenshot saved” toast after pressing F12 (clean doc captures) |
| `ARDUINO_IDE_CONFIG_DIR` | Original Arduino IDE 2.x config directory to inspect during import (default `~/.arduinoIDE`) |
| `ARDUINO_IDE_INSTALL_DIR` | Portable original Arduino IDE folder used for detection/uninstall instead of the registry entry |

## Performance benchmark

Measured with `scripts/benchmark.ps1 -Runs 5` on 2026-12-20 (Windows 11 Pro, Intel Core i7-12700, 20 logical cores, 15.7 GB RAM). The baseline is the official Arduino IDE 2.3.11 Windows x64 zip (its newest GitHub release); both apps were warmed up once, then measured over 5 runs. "Ready" means the app-specific loaded window title is present (`Blink | Arduino Ride` vs `Arduino IDE 2.x`); memory is summed over each app's full process tree after 12 s idle; idle CPU is sampled over the following 5 s.

| Metric (median) | Arduino Ride | Arduino IDE 2.3.11 | Difference |
|---|---:|---:|---:|
| Startup to first window | 0.30 s | 0.40 s | 1.3x faster |
| Startup to ready UI | **0.31 s** | **4.38 s** | **~14x faster** |
| Private memory (process tree) | **83.1 MB** | **843.7 MB** | **~10x less** |
| Working set (process tree, shared pages counted per process) | 79.9 MB | 975.5 MB | ~12x less |
| Processes | 1 | 11 | 10 fewer |
| Idle CPU | 0.0 ms/s | 6.2 ms/s | 6.2 ms/s lower |
| Disk footprint | 12.7 MB exe (+39.7 MB bundled CLI = **52.4 MB**) | 729.6 MB extracted (198.4 MB zip) | ~14x smaller extracted |

Raw samples: [benchmark-results.json](benchmark-results.json).

Interpretation and caveats:

- The UI shell is in the same class as a native widget app: single process, no Chromium/Node/Theia, roughly 10x less memory and roughly 14x faster from launch to a loaded editor. Those are the numbers users feel when opening the IDE.
- **Compile and upload are not faster**: Arduino Ride calls the same `arduino-cli`/`avr-gcc`/`avrdude` toolchain, so sketch build and upload wall time is dominated by the compiler and board, not the shell. The benchmark measures startup, idle footprint and packaging only.
- The upstream IDE includes features this rewrite does not (language server, debugger backend, cloud, extension host), so this is not a like-for-like feature comparison — only a measurement of launch/ready time and idle cost for the core workflow implemented here.
- Working-set sums for Electron count shared pages in each process and therefore overstate real physical RAM; private bytes is the fairer single figure. Both apps were measured on the same machine with warm file caches in separate isolated config directories.
- Reproduce on your machine with:
  ```powershell
  powershell -ExecutionPolicy Bypass -File scripts/benchmark.ps1 -Runs 5 -ArduinoIdeExe "C:\path\to\Arduino IDE.exe"
  ```

## Testing

```powershell
cargo test                              # 99 unit tests (offline: core IDE, migration, displays, simulator, MCP)
scripts/integration-test.ps1            # + 9 tests against real arduino-cli 1.6.0 (5 IDE + 4 simulator/MCP)
```

The integration tests are skipped when `ARDUINO_RIDE_TEST_CLI` is not set. They verify real compilation output and memory sections, compiler error diagnostics/line numbers, upload error JSON parsing, library index search, archive creation and board option parsing. The simulator tests also compile and emulate real sketches: scheduled button/analog/Serial inputs, GPIO/PWM/ADC outputs, reset, Leonardo USB Serial, compile-error reporting, and PNG screenshots + LCD text from Adafruit SSD1306 and LiquidCrystal_I2C sketches through the MCP server.

## Scope and known differences from upstream Arduino IDE 2.x

Arduino IDE 2.x is a large Electron/Theia/Monaco application, so this rewrite deliberately focuses on the core editing → compile → upload loop and the panels Arduino users touch every day. Not included:

- Hardware on-chip debugging (the Debug panel shows last-build info and actions instead) and the gRPC daemon protocol (one-shot CLI invocations are used instead; same toolchains and binaries).
- The bundled Arduino Language Server / clangd (completion, hover docs, live diagnostics) and Arduino Cloud sketch sync / accounts.
- Firmware updater, IDE auto-updater, multiple windows/workspaces, plugins/extensions.
- Physical board testing was not possible in this environment: compile/upload error paths and the serial stream parser/plotter are tested via unit/integration tests and the simulated stream hook.
- The AI MCP simulator runs instruction-level AVR emulation with 32-cycle peripheral batching: GPIO, PWM duty, Serial, timers and I2C OLED/LCD displays are covered, but ESP32/SAMD boards, SPI TFTs, NeoPixel timing, parallel-wired LCDs and physical uploads are not simulated. See [docs/mcp.md](docs/mcp.md) for the exact scope.
- The importer carries over every preference that has an equivalent in Arduino Ride and all user data (sketchbook, libraries, built-in libraries, platform libraries, installed cores/boards, board URLs, recent sketches, CLI directories). Theia-internal workspace storage, keymaps/snippets and Cloud/account sessions have no equivalent and are not imported. Uninstalling the original IDE removes only its application (through its uninstaller) and never the shared Arduino sketchbook, libraries, cores or the `.arduinoIDE` config.

## License

AGPL-3.0-or-later. See `LICENSE.txt` (the upstream Arduino IDE 2.x license text). Third-party components keep their own licenses: Arduino CLI (GPL-3.0-or-later), Open Sans and JetBrains Mono (SIL OFL 1.1 — licenses in `assets/fonts/`), litz-avr 0.17.0 emulator core (Apache-2.0 — see `third_party/litz-avr/LICENSE` and `NOTICE.md`), and the classic 5×7 LCD font from Adafruit GFX (public domain).
