# Arduino Ride AI Simulator (MCP)

`arduino-ride-mcp` is a local **Model Context Protocol** server that lets an AI agent compile a sketch, run the real AVR firmware on a simulated microcontroller, **see what is on the display**, **press buttons / turn potentiometers / type into Serial**, and **observe the outputs** — without any physical board.

It speaks MCP over stdio (JSON-RPC 2.0, newline-delimited or `Content-Length` framed) and works with any MCP-capable client: Claude Desktop, Claude Code, Cursor, Codex, OpenCode, or your own agent.

| Simulated OLED (U8g2, SSD1306 128x64) | Simulated LCD (LiquidCrystal_I2C, 16x2) |
|---|---|
| ![OLED](screenshots/sim-oled.png) | ![LCD](screenshots/sim-lcd-16x2.png) |

![SSD1306 128x32](screenshots/sim-oled-128x32.png) ![LCD 20x4](screenshots/sim-lcd-20x4.png)

## What the AI can do

- **Compile** sketches with `arduino-cli` and get diagnostics, memory usage and the `.hex` path.
- **Run real firmware** on an emulated ATmega328P / ATmega2560 / ATmega32U4: timers, interrupts, `millis()`/`delay()`, `Serial`, GPIO, PWM (`analogWrite`), ADC (`analogRead`), I2C (Wire), SPI, EEPROM.
- **Simulate inputs**:
  - digital pins (`INPUT`, `INPUT_PULLUP` buttons, switches) immediately or at exact millisecond offsets inside a run;
  - analog pins (`A0`…, 0–1023 or 0–5 V) for potentiometers and analog sensors;
  - Serial RX text as if typed in the Serial Monitor.
- **See the screen**: `sim_screenshot` returns PNG image content rendered from the simulated display:
  - **SSD1306 OLED** (I2C 0x3C/0x3D, 128x64 or 128x32) — auto-detected, pixel-exact GDDRAM;
  - **SH1106 OLED** (132-column controller) — attach explicitly;
  - **HD44780 character LCD** through a PCF8574 I2C backpack (16x2 auto-detected; 16x1, 20x4 or custom addresses attach explicitly) — the PNG is returned together with the visible rows as text.
- **See the outputs**: every `sim_run` returns the newly printed Serial text, driven GPIO pins, PWM duties, injected input state, display summaries and changed outputs. `sim_get_state` returns the full snapshot (recent edges, edge counts, PC, stop reason/fault, compile info).

Tested libraries: **Adafruit SSD1306 2.5.18** + **Adafruit GFX 2.0.1**, **U8g2 2.36.19** (SSD1306 128x64/128x32 and SH1106 128x64), **LiquidCrystal I2C 1.1.2** (16x2 and 20x4).

## Quick start

1. Install Arduino Ride with **`ArduinoRide-Setup.exe`** (or unzip the portable bundle). The MCP server is installed next to the app and bundled `arduino-cli.exe`:

   ```
   %LOCALAPPDATA%\Programs\Arduino Ride\arduino-ride-mcp.exe
   ```

2. Print a ready-to-paste MCP client configuration:

   ```powershell
   & "$env:LOCALAPPDATA\Programs\Arduino Ride\arduino-ride-mcp.exe" --print-config
   ```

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

3. Add that entry to your MCP client. Examples:

   **Claude Desktop** — `%APPDATA%\Claude\claude_desktop_config.json`:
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

   **Claude Code**:
   ```powershell
   claude mcp add arduino-ride -- "$env:LOCALAPPDATA\Programs\Arduino Ride\arduino-ride-mcp.exe"
   ```

   **Cursor** — `%USERPROFILE%\.cursor\mcp.json`: use the same `mcpServers` JSON block.

   **Codex CLI** — `%USERPROFILE%\.codex\config.toml`:
   ```toml
   [mcp_servers.arduino-ride]
   command = 'C:\Users\<you>\AppData\Local\Programs\Arduino Ride\arduino-ride-mcp.exe'
   args = []
   ```

   **OpenCode** — `opencode.json`:
   ```json
   {
     "$schema": "https://opencode.ai/config.json",
     "mcp": {
       "arduino-ride": {
         "type": "local",
         "command": ["C:\\Users\\<you>\\AppData\\Local\\Programs\\Arduino Ride\\arduino-ride-mcp.exe"],
         "enabled": true
       }
     }
   }
   ```

   Restart the client (or reload MCP servers) after editing its configuration.

4. Ask the agent to simulate something, for example:

   > Compile `C:\Users\me\Documents\Arduino\OledCounter`, simulate it on an Uno for 2 seconds, press the button on D2 at 1.5 s, and show me the OLED at 1 s and after the press.

## Using the standalone download

From the GitHub release or portable zip you can run `ArduinoRide-MCP.exe` directly; put `arduino-cli.exe` next to it, pass `--cli <path>`, or set `ARDUINO_CLI_PATH`. The server automatically finds Arduino Ride's settings and managed `arduino-cli.yaml` (so imported libraries, cores, sketchbook and Additional Boards Manager URLs are used). Without an Arduino Ride config it falls back to the normal `arduino-cli` defaults.

```powershell
ArduinoRide-MCP.exe --help
ArduinoRide-MCP.exe --version
ArduinoRide-MCP.exe --print-config --workspace D:\projects\firmware
```

### Options and environment variables

| Option | Environment | Meaning |
|---|---|---|
| `--workspace <DIR>` | `ARDUINO_RIDE_MCP_WORKSPACE` | Base folder for relative sketch/firmware/screenshot paths (default: current directory) |
| `--cli <PATH>` | `ARDUINO_CLI_PATH` | `arduino-cli` executable (default: Arduino Ride setting, then bundled/next-to-exe/PATH search) |
| `--cli-config-dir <DIR>` | `ARDUINO_RIDE_MCP_CLI_CONFIG_DIR` | Pass `--config-dir` to `arduino-cli` |
| `--cli-config <FILE>` | `ARDUINO_RIDE_MCP_CLI_CONFIG`, `ARDUINO_RIDE_CLI_CONFIG` | Pass `--config-file` to `arduino-cli` |
| `--config-dir <DIR>` | `ARDUINO_RIDE_CONFIG_DIR` | Arduino Ride settings/config folder |
| `--print-config` | | Print an MCP client `mcpServers` JSON entry and exit |

Precedence for the CLI config: `--cli-config` / env file → `--cli-config-dir` / env dir → Arduino Ride's `settings.json` `cli_config_file` → `<config-dir>/arduino-cli.yaml` → `arduino-cli` defaults.

## MCP tools

All tool results are JSON text. `sim_screenshot` also returns MCP `image` content blocks (base64 PNG). Errors are returned as MCP tool results with `isError: true` and a JSON body containing `error` (plus details such as compiler diagnostics).

| Tool | Purpose |
|---|---|
| `arduino_ride_info` | Whether `arduino-cli` is available (path/version), active sessions, configured paths, supported boards/displays and limitations |
| `arduino_compile` | Compile a sketch for an AVR board; returns diagnostics, flash/RAM usage and the `.hex` path |
| `sim_start` | Compile a sketch (or load a `.hex`/`.bin`) and start a named simulation session |
| `sim_run` | Advance simulated time by `ms`, with optional time-scheduled input `events`; returns new Serial output, outputs, inputs and display summaries |
| `sim_set_pin` | Drive a digital input pin HIGH/LOW (button pressed/released) immediately |
| `sim_set_analog` | Set an analog input (`value` 0–1023 or `volts` 0–5) |
| `sim_serial_send` | Queue text on Serial RX (optionally append a newline) |
| `sim_screenshot` | Return PNG image(s) of the display(s) plus metadata (LCD text rows, pixel count, display state); optionally save to disk |
| `sim_get_state` | Full state snapshot without images: outputs, inputs, displays, Serial, edge counts, recent transitions, PC/fault |
| `sim_get_serial` | Read (and optionally clear) captured Serial output |
| `sim_attach_display` | Attach/replace an SH1106, 20x4 LCD or custom-address display controller |
| `sim_reset` | Reset/reboot the MCU; inputs persist, Serial and displays are kept unless cleared/re-initialized |
| `sim_stop` | Stop a session and free it |

The `session` argument is optional when exactly one session is active.

### Starting a session

```json
{
  "name": "counter",
  "sketch": "C:\\Users\\me\\Documents\\Arduino\\OledCounter",
  "fqbn": "arduino:avr:uno"
}
```

- `sketch` may be a sketch folder or an `.ino` file; relative paths resolve from the workspace, current directory, then the sketchbook.
- `firmware` loads a prebuilt `.ino.hex` / `.bin` instead of compiling (ELF is not supported).
- `fqbn` accepts a full FQBN or an alias: `uno`, `nano`, `pro`, `mega`, `leonardo`, `micro`. Default: the last board used in Arduino Ride if it is supported, otherwise `arduino:avr:uno`.
- `displays` (optional) attaches displays before boot, e.g. `[{"type": "sh1106", "address": "0x3C"}]` or `[{"type": "lcd2004", "address": "0x27"}]`.

If compilation fails, `sim_start` returns `isError: true` with the compiler diagnostics under `compile.diagnostics`.

### Running and scheduling inputs

```json
{
  "session": "counter",
  "ms": 2000,
  "events": [
    {"at_ms": 300, "action": "analog", "analog": "A0", "value": 512},
    {"at_ms": 1000, "action": "pin", "pin": "D2", "high": false},
    {"at_ms": 1200, "action": "pin", "pin": "D2", "high": true},
    {"at_ms": 1500, "action": "serial", "data": "status\n"}
  ]
}
```

- `at_ms` is relative to the start of that `sim_run` call. Events at `0` apply before the first instruction; events after `ms` are reported in `events_not_reached`.
- A button wired to GND with `INPUT_PULLUP` reads `LOW` while `high` is `false` (pressed) and `HIGH` when `true` (released).
- Analog inputs use a 10-bit ADC with a 5 V reference: `value: 512` ≈ 2.502 V, `volts: 2.5` ≈ 511.5. Use `A0`… or the Arduino pin number (A0 = 14 on Uno, 54 on Mega, 18 on Leonardo).
- The emulator keeps running only inside `sim_run`; `ms` is limited to 600000 per call.

### Seeing the screen

```json
{"session": "counter", "scale": 4, "save_path": "shots/counter.png"}
```

The result contains a text block with metadata and then one image block per captured display:

```json
{
  "session": "counter",
  "elapsed_ms": 1500.0,
  "count": 1,
  "displays": [
    {
      "index": 0, "type": "ssd1306", "controller": "SSD1306", "address": "0x3C",
      "width": 128, "height": 64, "display_on": true, "pixels_lit": 754,
      "png_bytes": 3302, "saved_path": "...\\shots\\counter.png"
    }
  ]
}
```

LCD metadata additionally contains `"text": ["Hello LCD", "Ride 123"]`, cursor position, backlight, display/cursor/blink flags — useful for text-only reasoning without looking at the image.

- OLED default scale is 4 (512×256 for 128×64); LCD default scale is 8. `scale` accepts 1–12.
- `display` selects a 0-based index, an I2C address (`"0x3C"`), or a type (`"ssd1306"`, `"sh1106"`, `"hd44780"`/`"lcd"`). Default: all displays.
- With `save_path` and multiple displays, `-1`, `-2`, … are inserted before the extension.
- If no display has been detected yet, run longer (the sketch may not have initialized it) or attach it explicitly.

### Attaching displays explicitly

Auto-detection handles the common cases:

| Display | Address | Auto-detected? |
|---|---|---|
| SSD1306 128×64 or 128×32 OLED | I2C `0x3C` / `0x3D` | Yes (height follows the MUX ratio set by the library) |
| HD44780 16×2 LCD on PCF8574 backpack | `0x27` / `0x3F` (any `0x20–0x27`, `0x38–0x3F` single-byte writes) | Yes |
| SH1106 128×64 OLED | I2C `0x3C` / `0x3D` | No — attach `{"type":"sh1106"}` |
| HD44780 20×4 (or 16×1, custom I2C address) | e.g. `0x27` | No — attach `{"type":"lcd2004"}` or `{"type":"hd44780","cols":20,"rows":4,"address":"0x3F"}` |

Attach before the sketch runs using `sim_start.displays`, or on a running session with `sim_attach_display` followed by `sim_reset` + `sim_run` if the firmware had already tried to initialize the screen.

### Inspecting state and Serial

- `sim_run` returns `serial_new` (everything printed during that call, up to the last 16 000 characters), `outputs` (`digital`, `pwm`, `inputs`), `changed_outputs`, `displays`, `stop` (`budget`, `idle`, `halted`, `trap`), `fault`, `events_processed` / `events_not_reached`.
- `sim_get_state` returns the full snapshot including `recent_output_edges` (last 32 non-PWM transitions with timestamps), `edge_counts`, `serial` (last 4000 characters), `edge_counts`, `compile`, `pc`, `runs`/`resets`.
- `sim_get_serial` returns more of the serial log (up to 256 KiB are kept; use `max_chars` to tail) and can clear the buffer after reading.

PWM pins toggle hundreds of times per second, so `outputs.digital` reports the instantaneous level while `outputs.pwm` (and `pwm_duty` on the digital entry) reports the stable duty cycle, e.g. `analogWrite(9, 128)` → `"percent": 50.2`.

### Other input tools

```json
{"session": "counter", "pin": "D2", "high": false}
{"session": "counter", "pin": "A0", "volts": 2.5}
{"session": "counter", "data": "status", "newline": true}
```

These update state immediately and persist across `sim_run` calls and across `sim_reset` (reset re-applies current input levels). Scheduled events are usually more convenient for reproducible tests.

## Example agent workflow

```text
1. arduino_ride_info
2. arduino_compile {sketch, fqbn:"uno"}               (optional compile check)
3. sim_start {name:"demo", sketch, fqbn:"uno"}
4. sim_run {session:"demo", ms:1000}                  -> boots, prints Serial, display detected
5. sim_screenshot {session:"demo"}                    -> PNG + metadata
6. sim_run {session:"demo", ms:2000, events:[...]}    -> button/analog/serial inputs
7. sim_screenshot {session:"demo"}                    -> updated PNG
8. sim_get_state / sim_get_serial                     -> pins, PWM, text, diagnostics
9. sim_stop {session:"demo"}
```

A sketch only executes when `sim_run` is called. Firmware is compiled once per `sim_start`/`arduino_compile`; builds are cached under `<Arduino Ride config dir>/sim-build`.

## Supported hardware

| Board | FQBN | MCU | Notes |
|---|---|---|---|
| Arduino Uno | `arduino:avr:uno` | ATmega328P @ 16 MHz | D0–D13, A0–A5 (A0–A5 = pins 14–19); PWM D3, D5, D6, D9, D10, D11; LED D13 |
| Arduino Nano | `arduino:avr:nano` | ATmega328P | Same headers plus A6/A7 analog-only (pins 20/21) |
| Arduino Pro Mini | `arduino:avr:pro` | ATmega328P | Same as Nano mapping; 16 MHz timing assumed |
| Arduino Mega 2560 | `arduino:avr:mega` | ATmega2560 | D0–D53, A0–A15 (pins 54–69); PWM D2–D13, D44–D46; LED D13 |
| Arduino Leonardo / Micro | `arduino:avr:leonardo`, `arduino:avr:micro` | ATmega32U4 | D0–D30, A0–A11; USB CDC `Serial` works (wait for `Serial` before the first print, as on real hardware); PWM on D3, D5, D6, D9, D10, D11, D13 |
| ATtiny85 (third-party core) | FQBN containing `attiny85` | ATtiny85 @ 8 MHz | Basic GPIO/PWM; no analog input support in the simulator, not covered by the bundled tests |

Other architectures (ESP32, SAMD, RP2040, STM32, …) are rejected with a clear error.

Not simulated: Wi-Fi/Bluetooth/ESP32, hardware debugger, parallel HD44780 wiring, SPI TFT/ILI9341/ST7735, NeoPixel/WS2812 timing, servo pulses, real-time clock, USB HID/MIDI, or physical upload. The emulator is instruction-accurate enough for Arduino cores and libraries (timers, interrupts, UART, I2C, SPI, ADC), with peripherals advanced in 32-cycle batches (~2 µs granularity at 16 MHz): regular GPIO, PWM duty, Serial and I2C displays are accurate, but sub-microsecond bit-banged protocols may not be.

## How it works

- **CPU/peripherals**: a vendored copy of the pure-Rust [litz-avr 0.17.0](https://crates.io/crates/litz-avr) ATmega328P/2560/32U4/ATtiny85 core (`third_party/litz-avr`, Apache-2.0; see its `NOTICE.md` for local fixes). It models AVR instructions, interrupts, timers/PWM, USART, SPI, TWI (I2C), ADC, EEPROM, watchdog and the 32U4 USB controller. Arduino Ride adds a batched run loop, a full Leonardo/Micro USB CDC fix, and I2C display controllers.
- **Firmware**: real `.ino.hex` files produced by `arduino-cli compile` using the same AVR core/toolchain as Arduino Ride and the official IDE.
- **Displays**: `src/sim/display/oled.rs` models the SSD1306/SH1106 command state machine and GDDRAM; `lcd.rs` models the HD44780 controller plus PCF8574 backpack, its DDRAM/CGRAM and 5×7 font; frames are encoded as PNG with nearest-neighbour scaling.
- **MCP**: `src/bin/mcp.rs` + `src/mcp.rs` implement JSON-RPC stdio transport, tool schemas and result formatting; `src/sim/session.rs` manages sessions.

## Troubleshooting

| Symptom | Fix |
|---|---|
| `arduino-cli was not found` | Use the installed setup (bundles `arduino-cli.exe`), pass `--cli <path>`, or set `ARDUINO_CLI_PATH` |
| `Board 'esp32:...' is not supported` | The simulator only runs AVR boards; compile the sketch for an Uno/Nano/Mega/Leonardo to simulate its logic |
| `No such file or directory` / missing library in compile diagnostics | Install the library into the same CLI environment: Arduino Ride's Library Manager, or `arduino-cli lib install "<name>"` |
| `sim_screenshot` says no display detected | Run the sketch longer, make sure it calls `display.display()` / `u8g2.sendBuffer()` / `lcd.init()`, and check `sim_get_serial`/`sim_get_state`. Use `sim_attach_display` for SH1106 or 20×4 LCDs |
| Display image is shifted on an SH1106 | Attach it explicitly: `sim_start` `displays: [{"type":"sh1106"}]` or `sim_attach_display` then `sim_reset` |
| Leonardo/Micro Serial is empty | Wait for enumeration before printing (`while (!Serial) {}`) and run at least a few milliseconds; bytes printed before the USB host enumerates are dropped, as on real hardware |
| A simulation seems slow | Emulation is ~2–3× faster than real time; long busy-wait `delay()` loops still cost CPU time. Keep `sim_run` calls focused (e.g. 500–2000 ms) |
| Compile cache is stale | Call `arduino_compile` with `clean: true`, or delete `<config dir>/sim-build` |

## Security notes

- The MCP server runs locally and only starts child processes (`arduino-cli`, compilers) for sketches the client asks to compile. Sketches are executed inside the emulator, never on real hardware; no serial ports or uploads are touched.
- Build artifacts go to `<Arduino Ride config dir>/sim-build`. `sim_screenshot.save_path` writes PNG files to the path the client supplies.
- Only connect MCP clients you trust; like any coding agent with compiler access, an MCP client can compile the source it is given.
