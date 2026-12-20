//! Integration tests for the Arduino simulation + MCP server against a real
//! `arduino-cli` toolchain (with the `arduino:avr` core, Adafruit SSD1306 and
//! LiquidCrystal I2C installed). Skipped unless `ARDUINO_RIDE_TEST_CLI` and
//! `ARDUINO_RIDE_TEST_CONFIG_DIR` are set by `scripts/integration-test.ps1`.

use arduino_ride::mcp::McpServer;
use arduino_ride::sim::{ManagerOptions, SimManager};
use base64::Engine as _;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

struct Harness {
    server: McpServer,
    root: PathBuf,
    work: PathBuf,
}

impl Harness {
    fn new(tag: &str) -> Option<Self> {
        let cli = std::env::var("ARDUINO_RIDE_TEST_CLI").ok()?;
        let cli_config_dir = std::env::var("ARDUINO_RIDE_TEST_CONFIG_DIR").ok()?;
        if !Path::new(&cli).is_file() {
            return None;
        }
        let root = std::env::temp_dir().join(format!(
            "arduino-ride-sim-it-{tag}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let work = root.join("work");
        fs::create_dir_all(root.join("cfg")).unwrap();
        fs::create_dir_all(&work).unwrap();
        let manager = SimManager::new(ManagerOptions {
            config_dir: Some(root.join("cfg")),
            workspace: Some(work.clone()),
            cli: Some(PathBuf::from(cli)),
            cli_config: None,
            cli_config_dir: Some(PathBuf::from(cli_config_dir)),
        });
        Some(Self {
            server: McpServer::new(manager),
            root,
            work,
        })
    }

    fn sketch(&self, name: &str, source: &str) -> PathBuf {
        let dir = self.work.join(name);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(format!("{name}.ino")), source).unwrap();
        dir
    }

    fn rpc(&mut self, id: u64, method: &str, params: Value) -> Value {
        let response = self
            .server
            .handle(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))
            .expect("request must produce a response");
        assert!(
            response.get("error").is_none(),
            "JSON-RPC error: {response}"
        );
        response["result"].clone()
    }

    /// Calls a tool and returns (is_error, parsed_json_text, raw_result).
    fn tool(&mut self, id: u64, name: &str, arguments: Value) -> (bool, Value, Value) {
        let result = self.rpc(
            id,
            "tools/call",
            json!({ "name": name, "arguments": arguments }),
        );
        let is_error = result["isError"].as_bool().unwrap_or(false);
        let text = result["content"][0]["text"].as_str().unwrap_or("");
        let parsed: Value = serde_json::from_str(text).unwrap_or(Value::Null);
        (is_error, parsed, result)
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn png_bytes_from_tool_result(result: &Value) -> Vec<u8> {
    let image = result["content"]
        .as_array()
        .expect("content array")
        .iter()
        .find(|item| item["type"] == "image")
        .expect("image content block");
    assert_eq!(image["mimeType"], "image/png");
    let data = image["data"].as_str().expect("base64 image data");
    base64::engine::general_purpose::STANDARD
        .decode(data)
        .expect("valid base64")
}

#[test]
fn sim_runs_gpio_serial_analog_pwm_and_reset() {
    let Some(mut h) = Harness::new("io") else {
        eprintln!("skipping: set ARDUINO_RIDE_TEST_CLI and ARDUINO_RIDE_TEST_CONFIG_DIR");
        return;
    };
    let sketch = h.sketch(
        "IoBoard",
        r#"
void setup() {
  Serial.begin(115200);
  pinMode(9, OUTPUT);
  pinMode(2, INPUT_PULLUP);
  Serial.println("READY");
}
void loop() {
  static unsigned long last = 0;
  static int lastBtn = -1;
  int b = digitalRead(2);
  if (b != lastBtn) { lastBtn = b; Serial.print("BTN="); Serial.println(b); }
  while (Serial.available()) { int c = Serial.read(); Serial.print("RX="); Serial.println((char)c); }
  if (millis() - last >= 100) {
    last = millis();
    int v = analogRead(A0);
    Serial.print("A0="); Serial.print(v); Serial.print(" "); Serial.println(v > 100 ? "HIGH" : "LOW");
    analogWrite(9, map(v, 0, 1023, 0, 255));
  }
}
"#,
    );

    let (err, started, _) = h.tool(
        1,
        "sim_start",
        json!({"name": "io", "sketch": sketch.to_string_lossy(), "fqbn": "uno"}),
    );
    assert!(!err, "sim_start failed: {started}");
    assert_eq!(started["session"], "io");
    assert_eq!(started["mcu"], "atmega328p");
    assert_eq!(started["compile"]["success"], true);

    let events = json!([
        {"at_ms": 150, "action": "analog", "analog": "A0", "value": 512},
        {"at_ms": 200, "action": "pin", "pin": "D2", "high": false},
        {"at_ms": 350, "action": "serial", "data": "z\n"}
    ]);
    let (err, run, _) = h.tool(
        2,
        "sim_run",
        json!({"session": "io", "ms": 450, "events": events}),
    );
    assert!(!err, "sim_run failed: {run}");
    assert_eq!(run["stop"], "budget");
    assert_eq!(run["events_processed"], 3);
    assert_eq!(run["events_not_reached"], 0);
    let serial = run["serial_new"].as_str().unwrap();
    for needle in ["READY", "BTN=0", "A0=512 HIGH", "RX=z"] {
        assert!(
            serial.contains(needle),
            "serial missing {needle:?}:\n{serial}"
        );
    }
    let pwm = &run["outputs"]["pwm"][0];
    assert_eq!(pwm["pin"], 9);
    let percent = pwm["percent"].as_f64().unwrap();
    assert!(
        (48.0..=51.0).contains(&percent),
        "unexpected PWM duty {percent}"
    );
    assert_eq!(run["outputs"]["digital"][0]["pin"], 9);
    // While a PWM pin is switching, its instantaneous level depends on the
    // timer phase; the reported duty is the stable observation.
    let duty = run["outputs"]["digital"][0]["pwm_duty"].as_f64().unwrap();
    assert!((0.46..=0.52).contains(&duty), "unexpected D9 duty {duty}");
    assert_eq!(run["outputs"]["inputs"]["digital"][0]["pin"], 2);
    assert_eq!(run["outputs"]["inputs"]["digital"][0]["high"], false);

    // Immediate input tools: analog 5 V, button released, Serial input.
    let (err, _, _) = h.tool(
        3,
        "sim_set_analog",
        json!({"session": "io", "pin": "A0", "volts": 5.0}),
    );
    assert!(!err);
    let (err, _, _) = h.tool(
        4,
        "sim_set_pin",
        json!({"session": "io", "pin": "D2", "high": true}),
    );
    assert!(!err);
    let (err, _, _) = h.tool(
        5,
        "sim_serial_send",
        json!({"session": "io", "data": "q\n"}),
    );
    assert!(!err);
    let (err, run, _) = h.tool(6, "sim_run", json!({"session": "io", "ms": 250}));
    assert!(!err);
    let serial = run["serial_new"].as_str().unwrap();
    for needle in ["BTN=1", "A0=1023 HIGH", "RX=q"] {
        assert!(
            serial.contains(needle),
            "serial missing {needle:?}:\n{serial}"
        );
    }
    // analogWrite(255) drives the pin continuously high, so it is a digital output and not PWM.
    let outputs = &run["outputs"];
    assert!(outputs["pwm"].as_array().unwrap().is_empty());
    let d9 = outputs["digital"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["pin"] == 9)
        .expect("D9 output");
    assert_eq!(d9["high"], true);

    // Reset restarts time but re-applies inputs.
    let rpc = h.rpc(
        7,
        "tools/call",
        json!({"name": "sim_reset", "arguments": {"session": "io", "clear_serial": true}}),
    );
    let reset: Value = serde_json::from_str(rpc["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(reset["elapsed_ms"], 0.0);
    assert_eq!(reset["stop"], "reset");
    let (err, run, _) = h.tool(8, "sim_run", json!({"session": "io", "ms": 160}));
    assert!(!err);
    let serial = run["serial_new"].as_str().unwrap();
    for needle in ["READY", "BTN=1", "A0=1023 HIGH"] {
        assert!(
            serial.contains(needle),
            "serial after reset missing {needle:?}:\n{serial}"
        );
    }

    let (err, stopped, _) = h.tool(9, "sim_stop", json!({"session": "io"}));
    assert!(!err);
    assert_eq!(stopped["stopped"], "io");
    assert!(stopped["active_sessions"].as_array().unwrap().is_empty());
}

#[test]
fn sim_captures_oled_and_lcd_screens() {
    let Some(mut h) = Harness::new("screens") else {
        eprintln!("skipping: set ARDUINO_RIDE_TEST_CLI and ARDUINO_RIDE_TEST_CONFIG_DIR");
        return;
    };
    let oled_sketch = h.sketch(
        "OledHello",
        r#"
#include <Wire.h>
#include <Adafruit_GFX.h>
#include <Adafruit_SSD1306.h>
Adafruit_SSD1306 display(128, 64, &Wire, -1);
void setup() {
  Serial.begin(115200);
  if (!display.begin(SSD1306_SWITCHCAPVCC, 0x3C)) { Serial.println("OLED-FAIL"); return; }
  display.clearDisplay();
  display.setTextColor(SSD1306_WHITE);
  display.setTextSize(1);
  display.setCursor(0, 0);
  display.println("Hello OLED");
  display.fillRect(10, 40, 40, 10, SSD1306_WHITE);
  display.display();
  Serial.println("OLED-OK");
}
void loop() {}
"#,
    );
    let lcd_sketch = h.sketch(
        "LcdHello",
        r#"
#include <Wire.h>
#include <LiquidCrystal_I2C.h>
LiquidCrystal_I2C lcd(0x27, 16, 2);
void setup() {
  Serial.begin(115200);
  lcd.init();
  lcd.backlight();
  lcd.setCursor(0, 0);
  lcd.print("Hello LCD");
  lcd.setCursor(0, 1);
  lcd.print("Ride 123");
  Serial.println("LCD-OK");
}
void loop() {}
"#,
    );

    // ---- OLED ----------------------------------------------------------
    let (err, started, _) = h.tool(
        1,
        "sim_start",
        json!({"name": "oled", "sketch": oled_sketch.to_string_lossy(), "fqbn": "uno"}),
    );
    assert!(!err, "OLED sim_start failed: {started}");
    let (err, run, _) = h.tool(2, "sim_run", json!({"session": "oled", "ms": 1500}));
    assert!(!err);
    assert!(run["serial_new"].as_str().unwrap().contains("OLED-OK"));
    assert_eq!(run["displays"][0]["type"], "ssd1306");
    assert_eq!(run["displays"][0]["address"], "0x3C");
    let lit = run["displays"][0]["pixels_lit"].as_u64().unwrap();
    assert!(lit > 100, "expected text/rectangle pixels, got {lit}");

    let png_path = h.root.join("shots").join("oled.png");
    let (err, meta, raw) = h.tool(
        3,
        "sim_screenshot",
        json!({"session": "oled", "scale": 4, "save_path": png_path.to_string_lossy()}),
    );
    assert!(!err, "screenshot failed: {meta}");
    assert_eq!(raw["content"].as_array().unwrap().len(), 2);
    assert_eq!(raw["content"][0]["type"], "text");
    assert_eq!(raw["content"][1]["type"], "image");
    assert_eq!(meta["count"], 1);
    assert_eq!(meta["displays"][0]["width"], 128);
    assert_eq!(meta["displays"][0]["height"], 64);
    let png = png_bytes_from_tool_result(&raw);
    assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
    let saved = fs::read(&png_path).expect("saved screenshot file");
    assert_eq!(saved, png);
    assert_eq!(meta["displays"][0]["png_bytes"], png.len());

    // ---- LCD -----------------------------------------------------------
    let (err, started, _) = h.tool(
        4,
        "sim_start",
        json!({"name": "lcd", "sketch": lcd_sketch.to_string_lossy(), "fqbn": "uno"}),
    );
    assert!(!err, "LCD sim_start failed: {started}");
    let (err, run, _) = h.tool(5, "sim_run", json!({"session": "lcd", "ms": 1500}));
    assert!(!err);
    assert!(run["serial_new"].as_str().unwrap().contains("LCD-OK"));
    assert_eq!(run["displays"][0]["type"], "hd44780");
    assert_eq!(run["displays"][0]["address"], "0x27");
    let text = run["displays"][0]["text"].as_array().unwrap();
    assert_eq!(text[0], "Hello LCD");
    assert_eq!(text[1], "Ride 123");

    let (err, meta, raw) = h.tool(6, "sim_screenshot", json!({"session": "lcd"}));
    assert!(!err, "LCD screenshot failed: {meta}");
    let png = png_bytes_from_tool_result(&raw);
    assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
    assert!(png.len() > 1000);
    assert_eq!(meta["displays"][0]["text"][0], "Hello LCD");
    assert_eq!(meta["displays"][0]["text"][1], "Ride 123");
    assert_eq!(meta["displays"][0]["backlight"], true);

    // Selecting a missing display address is a tool error, not a crash.
    let (err, missing, _) = h.tool(
        7,
        "sim_screenshot",
        json!({"session": "lcd", "display": "0x3D"}),
    );
    assert!(err);
    assert!(missing["error"].as_str().unwrap().contains("0x3D"));
}

#[test]
fn sim_runs_leonardo_usb_serial_analog_and_pwm() {
    let Some(mut h) = Harness::new("leonardo") else {
        eprintln!("skipping: set ARDUINO_RIDE_TEST_CLI and ARDUINO_RIDE_TEST_CONFIG_DIR");
        return;
    };
    let sketch = h.sketch(
        "LeoBoard",
        r#"
void setup() {
  Serial.begin(115200);
  unsigned long t0 = millis();
  while (!Serial && (millis() - t0) < 500) {}
  pinMode(9, OUTPUT);
  pinMode(2, INPUT_PULLUP);
  Serial.println("LEO-READY");
}
void loop() {
  static unsigned long last = 0;
  static int lastBtn = -1;
  int b = digitalRead(2);
  if (b != lastBtn) { lastBtn = b; Serial.print("BTN="); Serial.println(b); }
  if (millis() - last >= 100) {
    last = millis();
    int v = analogRead(A0);
    Serial.print("A0="); Serial.println(v);
    analogWrite(9, map(v, 0, 1023, 0, 255));
  }
}
"#,
    );
    let (err, started, _) = h.tool(
        1,
        "sim_start",
        json!({"name": "leo", "sketch": sketch.to_string_lossy(), "fqbn": "leonardo"}),
    );
    assert!(!err, "Leonardo sim_start failed: {started}");
    assert_eq!(started["mcu"], "atmega32u4");
    let events = json!([
        {"at_ms": 150, "action": "analog", "analog": "A0", "value": 256},
        {"at_ms": 250, "action": "pin", "pin": "D2", "high": false}
    ]);
    let (err, run, _) = h.tool(
        2,
        "sim_run",
        json!({"session": "leo", "ms": 520, "events": events}),
    );
    assert!(!err, "Leonardo sim_run failed: {run}");
    assert_eq!(run["stop"], "budget");
    let serial = run["serial_new"].as_str().unwrap();
    for needle in ["LEO-READY", "BTN=0", "A0=256"] {
        assert!(
            serial.contains(needle),
            "Leonardo serial missing {needle:?}:\n{serial}"
        );
    }
    let pwm = run["outputs"]["pwm"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["pin"] == 9)
        .expect("Leonardo D9 PWM");
    let percent = pwm["percent"].as_f64().unwrap();
    assert!(
        (23.0..=27.0).contains(&percent),
        "unexpected Leonardo PWM {percent}"
    );
}

#[test]
fn sim_reports_compile_errors_before_starting() {
    let Some(mut h) = Harness::new("errors") else {
        eprintln!("skipping: set ARDUINO_RIDE_TEST_CLI and ARDUINO_RIDE_TEST_CONFIG_DIR");
        return;
    };
    let sketch = h.sketch(
        "BrokenSketch",
        "void setup() {\n  pinMode(13, OUTPUT)\n}\nvoid loop() {}\n",
    );

    let (err, compile, _) = h.tool(
        1,
        "arduino_compile",
        json!({"sketch": sketch.to_string_lossy(), "fqbn": "uno"}),
    );
    assert!(!err, "compile tool itself should not fail");
    assert_eq!(compile["success"], false);
    assert!(!compile["diagnostics"].as_array().unwrap().is_empty());
    assert!(compile["log_tail"].as_str().unwrap().contains("error"));

    let (err, failed, _) = h.tool(
        2,
        "sim_start",
        json!({"sketch": sketch.to_string_lossy(), "fqbn": "uno"}),
    );
    assert!(
        err,
        "sim_start must report a compile failure as a tool error"
    );
    assert_eq!(failed["compile"]["success"], false);
    assert!(!failed["compile"]["diagnostics"]
        .as_array()
        .unwrap()
        .is_empty());
    assert!(failed["error"]
        .as_str()
        .unwrap()
        .contains("Compilation failed"));

    let (err, unsupported, _) = h.tool(
        3,
        "sim_start",
        json!({"firmware": "does-not-exist.hex", "fqbn": "esp32:esp32:esp32"}),
    );
    assert!(err);
    assert!(unsupported["error"]
        .as_str()
        .unwrap()
        .contains("not supported"));
}
