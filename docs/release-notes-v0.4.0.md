# Duino Ride v0.4.0 — Rebrand + AI MCP Hardware Simulator

Everything in the product is now **Duino Ride**, with a new original logo and no Arduino branding in the app name, binaries, installer, paths or settings.

## What changed

### New brand and original icon

- App name, window title, welcome screen, menus, About dialog, toasts, status bar and docs are now **Duino Ride**.
- New original logo and application icon: a teal rounded square with a white **D** bowl and stem enclosing a forward play triangle (replacing the previous infinity mark).
- About dialog now links to this repository; legal notice states that Duino Ride is an independent project, not affiliated with or endorsed by Arduino SA, and that Arduino is a trademark of Arduino SA.

### Renamed files, paths and identifiers

| Before | Now |
|---|---|
| `arduino-ride.exe` | `duino-ride.exe` |
| `arduino-ride-mcp.exe` | `duino-ride-mcp.exe` |
| `ArduinoRide-Setup.exe` | `DuinoRide-Setup.exe` |
| `ArduinoRide-MCP.exe` | `DuinoRide-MCP.exe` |
| `arduino-ride-windows-x64.zip` | `duino-ride-windows-x64.zip` |
| `%LOCALAPPDATA%\Programs\Arduino Ride` | `%LOCALAPPDATA%\Programs\Duino Ride` |
| Start Menu / Desktop shortcut "Arduino Ride" | "Duino Ride" |
| Apps & Features entry `ArduinoRide` | `DuinoRide` |
| Cargo package/lib `arduino-ride` / `arduino_ride` | `duino-ride` / `duino_ride` |
| Env vars `ARDUINO_RIDE_*` | `DUINO_RIDE_*` (`CONFIG_DIR`, `CLI_CONFIG`, `EXAMPLES_DIR`, `DEMO_SERIAL`, `SCREENSHOT_ON_START`, `HIDE_SHOT_TOAST`, `TEST_CLI`, `TEST_CONFIG_DIR`, `MCP_*`) |
| Env var `ARDUINO_CLI_PATH` | `DUINO_CLI_PATH` |
| Env vars `ARDUINO_IDE_CONFIG_DIR`, `ARDUINO_IDE_INSTALL_DIR` | `DUINO_IDE_CONFIG_DIR`, `DUINO_IDE_INSTALL_DIR` |
| MCP server name `arduino-ride-mcp` | `duino-ride-mcp` |
| MCP tools `arduino_ride_info`, `arduino_compile` | `duino_ride_info`, `duino_compile` |
| GitHub repository `Therecalloftheonion/Arduino-ride` | `Therecalloftheonion/Duino-Ride` (old links redirect) |

All README and MCP documentation screenshots were regenerated with the new branding and logo (including the setup/import wizard, welcome screen, editor, managers, Serial Monitor/Plotter and Preferences).

### Kept for compatibility (upstream toolchain and formats)

These references are required to build and import real sketches and are not Duino Ride branding:

- The bundled third-party **`arduino-cli.exe` 1.6.0** and its arguments/environment (`--config-file`, `ARDUINO_DIRECTORIES_*`).
- Board FQBNs such as `arduino:avr:uno`, `arduino:avr:mega`, `arduino:avr:leonardo` and the Arduino AVR core's board packages.
- Sketch files (`.ino`, `Arduino.h`) and the shared Arduino directories (`Documents\Arduino`, `%LOCALAPPDATA%\Arduino15`, `~/.arduinoIDE`) so Duino Ride, the original Arduino IDE and the simulator share the same sketchbook, libraries, cores and board packages without copying.
- Import from an existing Arduino IDE 1.x/2.x installation and the optional uninstall of the original Arduino IDE application.
- Upstream AGPL license text (`LICENSE.txt`) and third-party notices (Arduino CLI GPL-3.0-or-later, litz-avr Apache-2.0, fonts OFL, classic 5×7 font public domain).

### Unchanged functionality

- Native Rust IDE (eframe/egui) with compile/upload via `arduino-cli`, Sketchbook, Boards Manager, Library Manager, editor, Serial Monitor/Plotter, preferences, IDE import wizard and one-click setup.
- AI MCP simulator (13 tools) with AVR emulation (Uno, Nano, Pro Mini, Mega 2560, Leonardo, Micro), simulated SSD1306/SH1106 OLEDs and HD44780 16x2/20x4 LCDs as PNG + text, digital/analog/Serial input injection (including millisecond-scheduled events), GPIO/PWM/Serial/USB-Serial outputs. See [docs/mcp.md](https://github.com/Therecalloftheonion/Duino-Ride/blob/main/docs/mcp.md).

## Downloads

| Asset | Description |
|---|---|
| `DuinoRide-Setup.exe` | Self-contained Windows x64 quick setup: IDE + MCP simulator + bundled CLI + examples + docs, Arduino IDE import, optional original-IDE uninstall, shortcuts, uninstaller |
| `DuinoRide-MCP.exe` | Standalone AI simulator MCP server (stdio) |
| `duino-ride-windows-x64.zip` | Portable bundle: `duino-ride.exe`, `DuinoRide-MCP.exe`, bundled `arduino-cli.exe`, examples and docs |
| `duino-ride.exe` | Standalone IDE executable |
| `SHA256SUMS.txt` | SHA-256 checksums for the four assets above |

## Verification

- 99 offline unit tests and 9 real-`arduino-cli` integration tests pass.
- New setup installer installed in an isolated environment, installed MCP binary matched `dist\DuinoRide-MCP.exe`, `duino-ride-mcp.exe --version` reports 0.4.0, and an end-to-end stdio smoke test (initialize, compile/start sketch, timed analog/button/Serial inputs, PWM output, stop) passed.
- Documentation screenshots recaptured from the 0.4.0 release build with the new logo and branding.
- Release asset SHA-256 digests verified against `SHA256SUMS.txt`.
