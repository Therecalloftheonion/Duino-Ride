# Arduino Ride v0.3.0 — AI MCP Hardware Simulator (Screens, Inputs, Outputs)

This release adds **`ArduinoRide-MCP.exe`**, a local Model Context Protocol server that lets an AI agent compile real Arduino sketches, run the firmware on an emulated AVR microcontroller, **see what is on simulated displays**, **inject buttons / analog sensors / Serial input**, and **observe the outputs** — with any MCP client (Claude Desktop, Claude Code, Cursor, Codex, OpenCode, ...).

## Highlights

- **MCP server with 13 tools** over stdio JSON-RPC 2.0 (newline-delimited or `Content-Length` framed):
  `arduino_ride_info`, `arduino_compile`, `sim_start`, `sim_run`, `sim_set_pin`, `sim_set_analog`, `sim_serial_send`, `sim_screenshot`, `sim_get_state`, `sim_get_serial`, `sim_attach_display`, `sim_reset`, `sim_stop`.
- **Real emulation, not a mock**: sketches are compiled with the bundled `arduino-cli` and executed as real `.ino.hex` firmware on a pure-Rust AVR core (vendored [litz-avr 0.17.0](https://crates.io/crates/litz-avr), Apache-2.0): AVR instructions, interrupts, timers, PWM, USART/Serial, I2C, SPI, ADC, EEPROM, watchdog.
- **Boards**: Arduino Uno, Nano, Pro Mini (ATmega328P), Mega 2560 (ATmega2560), Leonardo and Micro (ATmega32U4, including working USB CDC `Serial`), plus ATtiny85 FQBNs from third-party cores.
- **See the screen** (`sim_screenshot` returns PNG image content + JSON metadata):
  - SSD1306 OLED 128x64 and 128x32 at I2C `0x3C`/`0x3D` — auto-detected, rendered pixel-exactly from GDDRAM;
  - SH1106 128x64 (132-column controller) — attach explicitly with `{"type":"sh1106"}`;
  - HD44780 character LCD through a PCF8574 I2C backpack — 16x2 auto-detected at `0x27`/`0x3F`; attach for 20x4 (`{"type":"lcd2004"}`) or custom addresses; PNG plus the visible text rows.
  - Verified with **Adafruit SSD1306 2.5.18**, **U8g2 2.36.19** (SSD1306 128x64/128x32, SH1106) and **LiquidCrystal I2C 1.1.2** (16x2, 20x4).
- **Simulate inputs**:
  - digital pins (`INPUT`/`INPUT_PULLUP` buttons and switches) via `sim_set_pin` or timed events;
  - analog pins (10-bit ADC, `value` 0–1023 or `volts` 0–5) via `sim_set_analog` or timed events;
  - Serial RX text via `sim_serial_send` or timed events;
  - `sim_run.events` schedules any of these at exact millisecond offsets inside the run.
- **Observe outputs**: every `sim_run` returns new Serial text, driven GPIO levels, PWM duty cycles, input state, changed outputs and display summaries; `sim_get_state` adds edge counts, recent transitions, PC, stop reason/fault and compile info; `sim_get_serial` reads or clears the Serial log.
- **Quick configuration**: run `arduino-ride-mcp.exe --print-config` for a ready-to-paste `mcpServers` entry. The server reuses Arduino Ride's `settings.json` and managed `arduino-cli.yaml`, so imported sketchbook, libraries, cores and Additional Boards Manager URLs work immediately.

![Simulated U8g2 SSD1306 OLED](https://raw.githubusercontent.com/Therecalloftheonion/Arduino-ride/main/docs/screenshots/sim-oled.png)
![Simulated LiquidCrystal_I2C 16x2 LCD](https://raw.githubusercontent.com/Therecalloftheonion/Arduino-ride/main/docs/screenshots/sim-lcd-16x2.png)

## Quick start

1. Install with **`ArduinoRide-Setup.exe`** (or unzip the portable bundle). The MCP server is installed at `%LOCALAPPDATA%\Programs\Arduino Ride\arduino-ride-mcp.exe` together with `docs\mcp.md`.
2. Print your client entry:

   ```powershell
   & "$env:LOCALAPPDATA\Programs\Arduino Ride\arduino-ride-mcp.exe" --print-config
   ```

3. Add it to your MCP client, e.g. Claude Desktop / Cursor:

   ```json
   {
     "mcpServers": {
       "arduino-ride": {
         "command": "C:\\Users\\<you>\\AppData\\Local\\Programs\\Arduino Ride\\arduino-ride-mcp.exe",
         "args": []
       }
     }
   }
   ```

   Claude Code: `claude mcp add arduino-ride -- "$env:LOCALAPPDATA\Programs\Arduino Ride\arduino-ride-mcp.exe"`. More clients (Codex, OpenCode) are covered in [docs/mcp.md](https://github.com/Therecalloftheonion/Arduino-ride/blob/main/docs/mcp.md).

4. Ask the agent, for example: “Compile this sketch, run it on an Uno for 2 seconds, turn potentiometer A0 to the middle at 300 ms, press the button on D2 at 1 s, and show me the OLED and Serial output.”

## Downloads

| Asset | Description |
|---|---|
| `ArduinoRide-Setup.exe` | Self-contained quick setup (56.8 MB): IDE + MCP simulator (+ `docs\mcp.md`) + bundled Arduino CLI + examples, Arduino IDE import, optional uninstall of the original IDE, shortcuts, uninstaller |
| `ArduinoRide-MCP.exe` | Standalone AI simulator MCP server (3.1 MB) |
| `arduino-ride-windows-x64.zip` | Portable bundle (27.4 MB): IDE, MCP server, bundled CLI, examples and docs |
| `arduino-ride.exe` | Standalone IDE executable (12.9 MB) |
| `SHA256SUMS.txt` | SHA-256 checksums for all four assets |

Source archives are generated automatically by GitHub for the `v0.3.0` tag.

## Under the hood

- `src/sim/`: board/pin mapping tables, virtual I2C bus, SSD1306/SH1106 OLED controller model, HD44780+PCF8574 LCD model with the classic 5x7 font, PNG renderer, and the session/run manager.
- `src/mcp.rs` + `src/bin/mcp.rs`: JSON-RPC stdio server, tool schemas, argument validation, PNG image content blocks.
- `third_party/litz-avr/`: vendored Apache-2.0 AVR core with documented local changes (`NOTICE.md`):
  - `run_batched`: retire 32 cycles of instructions and advance peripherals once per batch (~12–15x faster than per-instruction peripheral clocking; ~2–3x faster than real time for typical sketches, 2 µs timing granularity).
  - ATmega32U4 fixes: Port F pin mask `0xF3`, `PLLCSR.PLOCK` reporting, scripted USB host fixes (UDINT clear polarity, 1 ms SOF interrupts for `USB_Flush`, non-destructive `UERST`, `RWAL`/`UEBCLX` synthesis, automatic control-transfer status stages) so Leonardo/Micro USB CDC `Serial` enumerates and works.
- Setup and portable packaging now embed/copy `ArduinoRide-MCP.exe`, `docs/mcp.md` and simulator screenshots.
- **Tests**: 99 offline unit tests (display controllers, pin maps, I2C auto-detection, MCP protocol/schemas, plus all previous IDE/migration tests) and 9 real-`arduino-cli` integration tests (5 existing + 4 new simulator/MCP tests covering scheduled GPIO/analog/Serial/PWM, reset, Leonardo USB Serial, compile errors, and OLED/LCD PNG + text capture). The setup installer (including the MCP server) was installed and launched in a clean isolated environment.

## Notes and limitations

- The simulator executes **AVR** firmware only. ESP32, SAMD, RP2040 and other architectures are rejected with a clear error.
- Simulated peripherals: GPIO, PWM duty, timers/interrupts, USART/USB Serial, ADC, SPI, I2C, EEPROM. Not simulated: Wi-Fi/Bluetooth, SPI TFT/ILI9341/ST7735 displays, NeoPixel/WS2812 timing, parallel-wired HD44780, servos, hardware debugger, physical uploads.
- Libraries must be installed in the same `arduino-cli` environment (Arduino Ride Library Manager or `arduino-cli lib install`); `sim_start` returns compiler diagnostics when a library is missing.
- On Leonardo/Micro, wait for USB enumeration (`while (!Serial) {}`) before the first print, as on real hardware.
- Full tool reference, timing/performance notes and troubleshooting: [docs/mcp.md](https://github.com/Therecalloftheonion/Arduino-ride/blob/main/docs/mcp.md).
- Arduino is a trademark of Arduino SA. This is an independent rewrite and is not affiliated with or endorsed by Arduino SA. License: AGPL-3.0-or-later (vendored litz-avr core: Apache-2.0).
