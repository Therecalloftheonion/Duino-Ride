//! Model Context Protocol (MCP) server for the Duino Ride simulator.
//!
//! Implements the MCP JSON-RPC 2.0 surface over stdio (`initialize`, `ping`,
//! `tools/list`, `tools/call`, plus harmless empty resources/prompts lists)
//! and exposes simulation, input-injection and display-capture tools to AI
//! agents.

use crate::sim::{DisplayRequest, SimError, SimManager};
use base64::Engine as _;
use serde_json::{json, Map, Value};
use std::fs;
use std::path::{Path, PathBuf};

pub const SERVER_NAME: &str = "duino-ride-mcp";
pub const DEFAULT_PROTOCOL_VERSION: &str = "2025-06-18";

pub struct McpServer {
    pub manager: SimManager,
}

impl McpServer {
    pub fn new(manager: SimManager) -> Self {
        Self { manager }
    }

    pub fn instructions() -> String {
        [
            "Duino Ride AI Simulator: run real Arduino sketches on a simulated AVR microcontroller and observe what they do.",
            "",
            "Typical loop:",
            "1. sim_start with a sketch folder/.ino (compiled by arduino-cli) or a prebuilt .hex, and a board such as arduino:avr:uno.",
            "2. sim_run for some simulated milliseconds. Time only advances inside sim_run. Optional scheduled `events` press buttons, change analog inputs or send serial bytes at chosen times.",
            "3. Observe: sim_screenshot returns PNG image(s) of detected OLED/LCD screens (plus LCD text); sim_run itself returns Serial output, GPIO/PWM outputs and input state; sim_get_state gives a full snapshot; sim_get_serial reads UART output.",
            "4. React: sim_set_pin, sim_set_analog, sim_serial_send change inputs for the next sim_run; sim_reset reboots; sim_stop frees the session.",
            "",
            "Boards simulated: Arduino Uno, Nano and Pro Mini (ATmega328P), Mega 2560 (ATmega2560), Leonardo/Micro (ATmega32U4), ATtiny85. Displays: SSD1306 I2C OLED (auto-detected at 0x3C/0x3D), SH1106 OLED (attach explicitly), HD44780 character LCD on a PCF8574 I2C backpack (auto-detected; 16x2 by default, attach for 20x4).",
            "",
            "Notes: sketches must compile for an AVR board; libraries must already be installed in the same arduino-cli environment (via Duino Ride's Library Manager, the original Arduino IDE's Library Manager, or `arduino-cli lib install`). Sketch paths may be absolute or relative to the server workspace/sketchbook. The emulator runs roughly 2-3x faster than real-time; interrupts, timers, Serial, I2C and GPIO are emulated at instruction level. WiFi/Bluetooth, ESP32/SAMD/RP2040 boards, hardware debuggers and SPI TFT/NeoPixel peripherals are not simulated. All tool results are JSON text; sim_screenshot also returns MCP image content blocks.",
        ]
        .join("\n")
    }

    // ------------------------------------------------------------------
    // JSON-RPC dispatch
    // ------------------------------------------------------------------

    /// Handles one JSON-RPC message. Returns `None` for notifications.
    pub fn handle(&mut self, message: Value) -> Option<Value> {
        if let Some(batch) = message.as_array() {
            let mut responses: Vec<Value> = Vec::new();
            for item in batch {
                if let Some(response) = self.handle(item.clone()) {
                    responses.push(response);
                }
            }
            return if responses.is_empty() {
                None
            } else {
                Some(Value::Array(responses))
            };
        }
        let obj = message.as_object()?;
        let id = obj.get("id").cloned().filter(|v| !v.is_null());
        let method = obj.get("method").and_then(Value::as_str);
        let Some(method) = method else {
            return id
                .map(|id| error_response(id, -32600, "Invalid Request: missing `method`", None));
        };
        let params = obj.get("params").cloned().unwrap_or(Value::Null);

        // Notifications never get a response.
        if id.is_none() {
            return None;
        }
        let id = id.unwrap_or(Value::Null);
        if method.starts_with("notifications/") {
            return None;
        }

        match method {
            "initialize" => {
                let requested = params
                    .get("protocolVersion")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or(DEFAULT_PROTOCOL_VERSION)
                    .to_owned();
                let result = json!({
                    "protocolVersion": requested,
                    "capabilities": {
                        "tools": { "listChanged": false }
                    },
                    "serverInfo": {
                        "name": SERVER_NAME,
                        "title": "Duino Ride AI Simulator",
                        "version": env!("CARGO_PKG_VERSION"),
                    },
                    "instructions": Self::instructions(),
                });
                Some(success_response(id, result))
            }
            "ping" => Some(success_response(id, json!({}))),
            "tools/list" => Some(success_response(id, json!({ "tools": tools() }))),
            "tools/call" => match self.call_tool(&params) {
                Ok(result) => Some(success_response(id, result)),
                Err((code, message, data)) => Some(error_response(id, code, &message, data)),
            },
            "resources/list" => Some(success_response(id, json!({ "resources": [] }))),
            "resources/templates/list" => {
                Some(success_response(id, json!({ "resourceTemplates": [] })))
            }
            "prompts/list" => Some(success_response(id, json!({ "prompts": [] }))),
            "logging/setLevel" => Some(success_response(id, json!({}))),
            other => Some(error_response(
                id,
                -32601,
                &format!("Method not found: {other}"),
                None,
            )),
        }
    }

    /// Convenience for line-oriented transports: parses JSON text and returns
    /// the response line (without trailing newline), or `None` for
    /// notifications / unparseable batches.
    pub fn handle_json_line(&mut self, line: &str) -> Option<String> {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return None;
        }
        let message: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(e) => {
                return Some(
                    error_response(Value::Null, -32700, &format!("Parse error: {e}"), None)
                        .to_string(),
                );
            }
        };
        self.handle(message).map(|v| v.to_string())
    }

    fn call_tool(&mut self, params: &Value) -> Result<Value, (i64, String, Option<Value>)> {
        let Some(obj) = params.as_object() else {
            return Err((
                -32602,
                "Invalid params: tools/call expects an object with `name` and `arguments`"
                    .to_owned(),
                None,
            ));
        };
        let Some(name) = obj.get("name").and_then(Value::as_str) else {
            return Err((
                -32602,
                "Invalid params: tools/call requires a string `name`".to_owned(),
                None,
            ));
        };
        let args = match obj.get("arguments") {
            None | Some(Value::Null) => json!({}),
            Some(Value::Object(_)) => obj.get("arguments").cloned().unwrap_or_else(|| json!({})),
            Some(_) => {
                return Err((
                    -32602,
                    "Invalid params: `arguments` must be an object".to_owned(),
                    None,
                ));
            }
        };

        match name {
            "duino_ride_info" => Ok(text_result(&self.manager.info())),
            "duino_compile" => Ok(match self.tool_compile(&args) {
                Ok(v) => text_result(&v),
                Err(e) => error_result(&e.message, e.data.as_ref()),
            }),
            "sim_start" => Ok(match self.tool_start(&args) {
                Ok(v) => text_result(&v),
                Err(e) => error_result(&e.message, e.data.as_ref()),
            }),
            "sim_run" => Ok(match self.tool_run(&args) {
                Ok(v) => text_result(&v),
                Err(e) => error_result(&e.message, e.data.as_ref()),
            }),
            "sim_set_pin" => Ok(match self.tool_set_pin(&args) {
                Ok(v) => text_result(&v),
                Err(e) => error_result(&e.message, e.data.as_ref()),
            }),
            "sim_set_analog" => Ok(match self.tool_set_analog(&args) {
                Ok(v) => text_result(&v),
                Err(e) => error_result(&e.message, e.data.as_ref()),
            }),
            "sim_serial_send" => Ok(match self.tool_serial_send(&args) {
                Ok(v) => text_result(&v),
                Err(e) => error_result(&e.message, e.data.as_ref()),
            }),
            "sim_screenshot" => Ok(match self.tool_screenshot(&args) {
                Ok(v) => v,
                Err(e) => error_result(&e.message, e.data.as_ref()),
            }),
            "sim_get_state" => Ok(match self.tool_get_state(&args) {
                Ok(v) => text_result(&v),
                Err(e) => error_result(&e.message, e.data.as_ref()),
            }),
            "sim_get_serial" => Ok(match self.tool_get_serial(&args) {
                Ok(v) => text_result(&v),
                Err(e) => error_result(&e.message, e.data.as_ref()),
            }),
            "sim_attach_display" => Ok(match self.tool_attach_display(&args) {
                Ok(v) => text_result(&v),
                Err(e) => error_result(&e.message, e.data.as_ref()),
            }),
            "sim_reset" => Ok(match self.tool_reset(&args) {
                Ok(v) => text_result(&v),
                Err(e) => error_result(&e.message, e.data.as_ref()),
            }),
            "sim_stop" => Ok(match self.tool_stop(&args) {
                Ok(v) => text_result(&v),
                Err(e) => error_result(&e.message, e.data.as_ref()),
            }),
            other => Err((
                -32602,
                format!("Unknown tool: {other}"),
                Some(json!({ "available_tools": tool_names() })),
            )),
        }
    }

    // ------------------------------------------------------------------
    // Tool implementations
    // ------------------------------------------------------------------

    fn tool_compile(&self, args: &Value) -> Result<Value, SimError> {
        let sketch = req_str(args, "sketch")?;
        let fqbn = opt_str(args, "fqbn");
        let clean = opt_bool(args, "clean")?.unwrap_or(false);
        let warnings = opt_str(args, "warnings");
        let mut board_options = std::collections::BTreeMap::new();
        if let Some(value) = args.get("board_options").filter(|v| !v.is_null()) {
            let obj = value
                .as_object()
                .ok_or_else(|| SimError::new("`board_options` must be an object of strings"))?;
            for (key, value) in obj {
                let text = match value {
                    Value::String(s) => s.clone(),
                    Value::Number(n) => n.to_string(),
                    Value::Bool(b) => b.to_string(),
                    _ => {
                        return Err(SimError::new(format!(
                            "board_options.{key} must be a string"
                        )));
                    }
                };
                board_options.insert(key.clone(), text);
            }
        }
        let summary = self.manager.compile_sketch(
            &sketch,
            fqbn.as_deref(),
            board_options,
            clean,
            warnings.as_deref(),
        )?;
        let mut value = serde_json::to_value(&summary).map_err(|e| SimError::new(e.to_string()))?;
        if !summary.success {
            if let Some(obj) = value.as_object_mut() {
                obj.insert(
                    "hint".into(),
                    json!("Fix the diagnostics above and call duino_compile again, or start the simulation with sim_start once compilation succeeds."),
                );
            }
        }
        Ok(value)
    }

    fn tool_start(&mut self, args: &Value) -> Result<Value, SimError> {
        let mut displays = Vec::new();
        if let Some(value) = args.get("displays").filter(|v| !v.is_null()) {
            let array = value
                .as_array()
                .ok_or_else(|| SimError::new("`displays` must be an array of display objects"))?;
            for item in array {
                displays.push(DisplayRequest::from_json(item).map_err(SimError::new)?);
            }
        }
        let request = crate::sim::StartRequest {
            name: opt_str(args, "name"),
            sketch: opt_str(args, "sketch"),
            firmware: opt_str(args, "firmware"),
            fqbn: opt_str(args, "fqbn"),
            displays,
        };
        self.manager.start(request)
    }

    fn tool_run(&mut self, args: &Value) -> Result<Value, SimError> {
        let session = opt_str(args, "session");
        let ms = req_f64(args, "ms")?;
        let events: Vec<Value> = match args.get("events") {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::Array(items)) => items.clone(),
            Some(_) => return Err(SimError::new("`events` must be an array of event objects")),
        };
        let session = self.manager.session_mut(session.as_deref())?;
        session.run(ms, &events)
    }

    fn tool_set_pin(&mut self, args: &Value) -> Result<Value, SimError> {
        let session_id = opt_str(args, "session");
        let pin = args
            .get("pin")
            .filter(|v| !v.is_null())
            .ok_or_else(|| {
                SimError::new("Missing required argument `pin` (for example 2 or \"D2\")")
            })?
            .clone();
        let high_value = args
            .get("high")
            .or_else(|| args.get("level"))
            .filter(|v| !v.is_null())
            .ok_or_else(|| {
                SimError::new("Missing required argument `high` (true = HIGH, false = LOW)")
            })?;
        let high = parse_logic_level(high_value)?;
        let session = self.manager.session_mut(session_id.as_deref())?;
        session.set_digital(&pin, high).map_err(SimError::new)
    }

    fn tool_set_analog(&mut self, args: &Value) -> Result<Value, SimError> {
        let session_id = opt_str(args, "session");
        let pin = args
            .get("pin")
            .or_else(|| args.get("analog"))
            .filter(|v| !v.is_null())
            .ok_or_else(|| {
                SimError::new("Missing required argument `pin` (for example \"A0\" or 14)")
            })?
            .clone();
        let value = opt_f64(args, "value")?;
        let volts = opt_f64(args, "volts")?;
        let microvolts = opt_f64(args, "microvolts")?;
        if value.is_none() && volts.is_none() && microvolts.is_none() {
            return Err(SimError::new(
                "Missing analog value: pass `value` (0-1023), `volts` (0-5) or `microvolts`",
            ));
        }
        let session = self.manager.session_mut(session_id.as_deref())?;
        session
            .set_analog_value(&pin, value, volts, microvolts)
            .map_err(SimError::new)
    }

    fn tool_serial_send(&mut self, args: &Value) -> Result<Value, SimError> {
        let session_id = opt_str(args, "session");
        let data = req_str(args, "data")?;
        let newline = opt_bool(args, "newline")?.unwrap_or(false);
        let mut bytes = data.into_bytes();
        if newline {
            bytes.push(b'\n');
        }
        let session = self.manager.session_mut(session_id.as_deref())?;
        Ok(session.serial_send(&bytes))
    }

    fn tool_screenshot(&mut self, args: &Value) -> Result<Value, SimError> {
        let session_id = opt_str(args, "session");
        let display = args.get("display").filter(|v| !v.is_null()).cloned();
        let scale = opt_u32(args, "scale")?;
        if let Some(s) = scale {
            if !(1..=12).contains(&s) {
                return Err(SimError::new("`scale` must be between 1 and 12"));
            }
        }
        let save_path = opt_str(args, "save_path").map(PathBuf::from);
        let (sid, elapsed) = {
            let session = self.manager.session(session_id.as_deref())?;
            (session.id.clone(), session.elapsed_ms())
        };
        let captures = self
            .manager
            .session(session_id.as_deref())?
            .capture(display.as_ref(), scale)?;

        let mut saved_paths: Vec<PathBuf> = Vec::new();
        if let Some(base) = &save_path {
            let targets = screenshot_paths(base, captures.len());
            for (capture, path) in captures.iter().zip(targets.iter()) {
                if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
                    fs::create_dir_all(parent).map_err(|e| {
                        SimError::new(format!(
                            "Could not create folder {} for screenshot: {e}",
                            parent.display()
                        ))
                    })?;
                }
                fs::write(path, &capture.png).map_err(|e| {
                    SimError::new(format!(
                        "Could not save screenshot to {}: {e}",
                        path.display()
                    ))
                })?;
                saved_paths.push(path.clone());
            }
        }

        let mut display_meta = Vec::new();
        for (index, capture) in captures.iter().enumerate() {
            let mut info = capture.info.clone();
            if let Some(path) = saved_paths.get(index) {
                if let Some(obj) = info.as_object_mut() {
                    obj.insert(
                        "saved_path".into(),
                        json!(path.to_string_lossy().into_owned()),
                    );
                }
            }
            if let Some(obj) = info.as_object_mut() {
                obj.insert("png_bytes".into(), json!(capture.png.len()));
            }
            display_meta.push(info);
        }
        let meta = json!({
            "session": sid,
            "elapsed_ms": (elapsed * 1000.0).round() / 1000.0,
            "count": captures.len(),
            "displays": display_meta,
            "saved_paths": saved_paths.iter().map(|p| p.to_string_lossy().into_owned()).collect::<Vec<_>>(),
            "note": "Each PNG image follows this text block as an MCP image content item, in the same order as `displays`.",
        });
        let mut content = vec![json!({
            "type": "text",
            "text": pretty_json(&meta),
        })];
        for capture in &captures {
            content.push(json!({
                "type": "image",
                "data": base64::engine::general_purpose::STANDARD.encode(&capture.png),
                "mimeType": "image/png",
            }));
        }
        Ok(json!({ "content": content, "isError": false }))
    }

    fn tool_get_state(&mut self, args: &Value) -> Result<Value, SimError> {
        let session_id = opt_str(args, "session");
        let session = self.manager.session(session_id.as_deref())?;
        Ok(session.state_json(4000))
    }

    fn tool_get_serial(&mut self, args: &Value) -> Result<Value, SimError> {
        let session_id = opt_str(args, "session");
        let max_chars = opt_u32(args, "max_chars")?.unwrap_or(8000) as usize;
        let clear = opt_bool(args, "clear")?.unwrap_or(false);
        let session = self.manager.session_mut(session_id.as_deref())?;
        Ok(session.serial_result(max_chars, clear))
    }

    fn tool_attach_display(&mut self, args: &Value) -> Result<Value, SimError> {
        let session_id = opt_str(args, "session");
        if args
            .get("type")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .is_none()
        {
            return Err(SimError::new(
                "Missing required argument `type` (ssd1306, sh1106, hd44780 or lcd2004)",
            ));
        }
        let request = DisplayRequest::from_json(args).map_err(SimError::new)?;
        let session = self.manager.session_mut(session_id.as_deref())?;
        let info = session.attach_display(&request).map_err(SimError::new)?;
        Ok(json!({
            "session": session.id,
            "display": info,
            "note": "If the sketch had already tried to initialize this display, call sim_reset and run again so it re-sends its initialization sequence to the newly attached controller.",
        }))
    }

    fn tool_reset(&mut self, args: &Value) -> Result<Value, SimError> {
        let session_id = opt_str(args, "session");
        let clear_serial = opt_bool(args, "clear_serial")?.unwrap_or(false);
        let session = self.manager.session_mut(session_id.as_deref())?;
        Ok(session.reset(clear_serial))
    }

    fn tool_stop(&mut self, args: &Value) -> Result<Value, SimError> {
        let session_id = opt_str(args, "session");
        self.manager.stop(session_id.as_deref())
    }
}

// ---------------------------------------------------------------------------
// Argument parsing helpers
// ---------------------------------------------------------------------------

fn pretty_json(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_else(|_| "{}".to_owned())
}

fn text_result(value: &Value) -> Value {
    json!({
        "content": [{ "type": "text", "text": pretty_json(value) }],
        "isError": false,
    })
}

fn error_result(message: &str, data: Option<&Value>) -> Value {
    let payload = match data {
        Some(Value::Object(map)) => {
            let mut m = map.clone();
            m.insert("error".into(), json!(message));
            Value::Object(m)
        }
        Some(other) => json!({ "error": message, "details": other }),
        None => json!({ "error": message }),
    };
    json!({
        "content": [{ "type": "text", "text": pretty_json(&payload) }],
        "isError": true,
    })
}

fn success_response(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn error_response(id: Value, code: i64, message: &str, data: Option<Value>) -> Value {
    let mut error = Map::new();
    error.insert("code".into(), json!(code));
    error.insert("message".into(), json!(message));
    if let Some(data) = data {
        error.insert("data".into(), data);
    }
    json!({ "jsonrpc": "2.0", "id": id, "error": Value::Object(error) })
}

fn parse_logic_level(value: &Value) -> Result<bool, SimError> {
    match value {
        Value::Bool(b) => Ok(*b),
        Value::Number(n) => Ok(n.as_f64().map(|v| v != 0.0).unwrap_or(false)),
        Value::String(s) => match s.trim().to_ascii_lowercase().as_str() {
            "high" | "1" | "true" | "on" | "h" => Ok(true),
            "low" | "0" | "false" | "off" | "l" => Ok(false),
            other => Err(SimError::new(format!(
                "invalid logic level `{other}` (use true/false, 1/0 or \"HIGH\"/\"LOW\")"
            ))),
        },
        _ => Err(SimError::new(
            "logic level must be true/false, 1/0 or \"HIGH\"/\"LOW\"",
        )),
    }
}

fn req_str(args: &Value, key: &str) -> Result<String, SimError> {
    opt_str(args, key)
        .ok_or_else(|| SimError::new(format!("Missing required argument `{key}` (a string)")))
}

fn opt_str(args: &Value, key: &str) -> Option<String> {
    match args.get(key) {
        Some(Value::String(s)) if !s.trim().is_empty() => Some(s.clone()),
        _ => None,
    }
}

fn req_f64(args: &Value, key: &str) -> Result<f64, SimError> {
    opt_f64(args, key)?
        .ok_or_else(|| SimError::new(format!("Missing required numeric argument `{key}`")))
}

fn opt_f64(args: &Value, key: &str) -> Result<Option<f64>, SimError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => n
            .as_f64()
            .map(Some)
            .ok_or_else(|| SimError::new(format!("`{key}` must be a finite number"))),
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                return Ok(None);
            }
            trimmed
                .parse::<f64>()
                .map(Some)
                .map_err(|_| SimError::new(format!("`{key}` must be a number (got `{s}`)")))
        }
        Some(_) => Err(SimError::new(format!("`{key}` must be a number"))),
    }
}

fn opt_bool(args: &Value, key: &str) -> Result<Option<bool>, SimError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => parse_logic_level(v).map(Some),
    }
}

fn opt_u32(args: &Value, key: &str) -> Result<Option<u32>, SimError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => {
            let v = n
                .as_u64()
                .filter(|v| *v <= u64::from(u32::MAX))
                .ok_or_else(|| SimError::new(format!("`{key}` must be a non-negative integer")))?;
            Ok(Some(v as u32))
        }
        Some(Value::String(s)) => s
            .trim()
            .parse::<u32>()
            .map(Some)
            .map_err(|_| SimError::new(format!("`{key}` must be a non-negative integer"))),
        Some(_) => Err(SimError::new(format!(
            "`{key}` must be a non-negative integer"
        ))),
    }
}

fn screenshot_paths(base: &Path, count: usize) -> Vec<PathBuf> {
    if count <= 1 {
        return vec![base.to_path_buf()];
    }
    let parent = base.parent().map(Path::to_path_buf).unwrap_or_default();
    let stem = base
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "display".to_owned());
    let ext = base
        .extension()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "png".to_owned());
    (0..count)
        .map(|i| parent.join(format!("{stem}-{}.{}", i + 1, ext)))
        .collect()
}

// ---------------------------------------------------------------------------
// Tool catalogue (MCP JSON Schema)
// ---------------------------------------------------------------------------

fn tool_names() -> Vec<&'static str> {
    vec![
        "duino_ride_info",
        "duino_compile",
        "sim_start",
        "sim_run",
        "sim_set_pin",
        "sim_set_analog",
        "sim_serial_send",
        "sim_screenshot",
        "sim_get_state",
        "sim_get_serial",
        "sim_attach_display",
        "sim_reset",
        "sim_stop",
    ]
}

fn session_property() -> Value {
    json!({
        "type": "string",
        "description": "Simulation session id returned by sim_start (e.g. \"sim1\"). Optional when exactly one session is active."
    })
}

fn pin_schema(description: &str) -> Value {
    json!({
        "anyOf": [
            { "type": "integer", "minimum": 0, "maximum": 69 },
            { "type": "string" }
        ],
        "description": description,
    })
}

fn tools() -> Vec<Value> {
    vec![
        json!({
            "name": "duino_ride_info",
            "title": "Duino Ride simulator info",
            "description": "Report whether arduino-cli is available (path + version), the active simulation sessions, configured paths, supported boards and simulated displays/peripherals. Call this first if another tool says arduino-cli or a board is missing.",
            "inputSchema": { "type": "object", "properties": {} },
            "annotations": { "readOnlyHint": true, "openWorldHint": false }
        }),
        json!({
            "name": "duino_compile",
            "title": "Compile Arduino sketch",
            "description": "Compile an Arduino sketch for an AVR board with arduino-cli without starting a simulation. Returns success, diagnostics with file/line, flash/RAM usage and the .hex path. Use it to iterate on compile errors before sim_start.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "sketch": { "type": "string", "description": "Sketch folder or .ino file. Relative paths resolve from the MCP workspace, then the sketchbook." },
                    "fqbn": { "type": "string", "description": "Board FQBN or alias: uno, nano, pro, mega, leonardo, micro, or a full FQBN like arduino:avr:uno. Defaults to the last board used in Duino Ride if supported, else arduino:avr:uno." },
                    "board_options": { "type": "object", "additionalProperties": { "type": "string" }, "description": "Optional arduino-cli board options, e.g. {\"cpu\":\"atmega328old\"}." },
                    "clean": { "type": "boolean", "description": "Rebuild from scratch instead of using cached objects (default false)." },
                    "warnings": { "type": "string", "enum": ["none", "default", "more", "all"], "description": "Compiler warning level." }
                },
                "required": ["sketch"]
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false }
        }),
        json!({
            "name": "sim_start",
            "title": "Start MCU simulation",
            "description": "Compile a sketch (or load a prebuilt .hex/.bin) and start a simulated AVR board. Returns a session id used by every other sim_* tool. Supported boards: arduino:avr:uno, nano, pro (ATmega328P); mega (ATmega2560); leonardo, micro (ATmega32U4); ATtiny85. The sketch runs only when you call sim_run. Display controllers are auto-detected on their I2C addresses, so `displays` is only needed for SH1106 or non-default LCD geometry.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "sketch": { "type": "string", "description": "Sketch folder or .ino file to compile and simulate. Optional when `firmware` is given; defaults to the last sketch opened in Duino Ride." },
                    "firmware": { "type": "string", "description": "Path to a prebuilt .hex or .bin firmware image to load instead of compiling (ELF is not supported)." },
                    "fqbn": { "type": "string", "description": "Board FQBN or alias (uno, nano, pro, mega, leonardo, micro). Defaults to the last supported board in Duino Ride, else arduino:avr:uno. Required to match the firmware if you pass `firmware` explicitly for a non-Uno board." },
                    "name": { "type": "string", "description": "Optional session id (letters/digits); auto-named sim1, sim2, ... when omitted." },
                    "displays": {
                        "type": "array",
                        "description": "Optional displays to attach before boot. Usually unnecessary: SSD1306 at 0x3C/0x3D and 16x2 HD44780 on PCF8574 are auto-detected.",
                        "items": {
                            "type": "object",
                            "properties": {
                                "type": { "type": "string", "enum": ["ssd1306", "sh1106", "hd44780", "lcd2004", "auto"] },
                                "address": { "anyOf": [{ "type": "string" }, { "type": "integer" }], "description": "I2C address, e.g. \"0x3C\" or \"0x27\"." },
                                "width": { "type": "integer" },
                                "height": { "type": "integer", "description": "OLED height: 64 or 32." },
                                "cols": { "type": "integer", "description": "LCD columns (default 16)." },
                                "rows": { "type": "integer", "description": "LCD rows (default 2; 4 for 20x4)." }
                            }
                        }
                    }
                }
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": false, "openWorldHint": false }
        }),
        json!({
            "name": "sim_run",
            "title": "Run simulation / apply timed inputs",
            "description": "Advance the simulated MCU by `ms` simulated milliseconds. Time only moves here; boot code runs at the start of the first call. Optional `events` inject inputs during this run (at_ms is relative to the start of this call). Returns stop reason, newly printed Serial text, changed/current GPIO + PWM outputs, inputs and display summaries. Use sim_screenshot to see the display.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "session": session_property(),
                    "ms": { "type": "number", "minimum": 0, "description": "Simulated milliseconds to run (for example 500 or 1000). Maximum 600000 per call. Emulation runs roughly 2-3x faster than real time." },
                    "events": {
                        "type": "array",
                        "description": "Timed input events. Examples: {\"at_ms\":200,\"action\":\"pin\",\"pin\":\"D2\",\"high\":false} (press a button to GND), {\"at_ms\":700,\"action\":\"pin\",\"pin\":\"D2\",\"high\":true} (release), {\"at_ms\":100,\"action\":\"analog\",\"analog\":\"A0\",\"value\":512} (potentiometer mid-scale), {\"at_ms\":300,\"action\":\"serial\",\"data\":\"on\\n\"} (type into Serial).",
                        "items": {
                            "type": "object",
                            "properties": {
                                "at_ms": { "type": "number", "minimum": 0, "description": "Milliseconds from the start of this sim_run call." },
                                "action": { "type": "string", "enum": ["pin", "analog", "serial"], "description": "Event kind. May be omitted when unambiguous (pin+high, analog/volts, or serial/data)." },
                                "pin": { "anyOf": [{ "type": "integer" }, { "type": "string" }], "description": "Digital pin (2, \"D2\", \"A0\") for pin events; analog pin (\"A0\" or 14) for analog events." },
                                "high": { "anyOf": [{ "type": "boolean" }, { "type": "integer" }, { "type": "string" }], "description": "true/high or false/low for pin events." },
                                "level": { "anyOf": [{ "type": "boolean" }, { "type": "integer" }, { "type": "string" }], "description": "Alias for high." },
                                "analog": { "anyOf": [{ "type": "string" }, { "type": "integer" }], "description": "Analog pin name such as \"A0\" (or Arduino pin number) for analog events." },
                                "value": { "type": "number", "description": "Analog value 0-1023 (5 V reference)." },
                                "volts": { "type": "number", "description": "Analog voltage 0-5 V (alternative to value)." },
                                "serial": { "type": "string", "description": "Text to send to the sketch's Serial RX for serial events." },
                                "data": { "type": "string", "description": "Alias for serial." },
                                "bytes": { "type": "array", "items": { "type": "integer", "minimum": 0, "maximum": 255 }, "description": "Raw bytes for serial events (alternative to serial/data)." }
                            },
                            "required": ["at_ms"]
                        }
                    }
                },
                "required": ["ms"]
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": false, "openWorldHint": false }
        }),
        json!({
            "name": "sim_set_pin",
            "title": "Drive a digital input pin",
            "description": "Set the external level on a digital input pin (HIGH or LOW) immediately; it persists for future runs. For a button wired to GND with INPUT_PULLUP: high=false while pressed, high=true while released. The pin must be configured as an input by the sketch. For timed presses use sim_run events instead.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "session": session_property(),
                    "pin": pin_schema("Arduino digital pin number or name, e.g. 2 or \"D2\" (analog pins like \"A0\" also work as digital pins 14+)."),
                    "high": { "type": "boolean", "description": "true = drive HIGH (5 V), false = drive LOW (0 V / GND)." }
                },
                "required": ["pin", "high"]
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false }
        }),
        json!({
            "name": "sim_set_analog",
            "title": "Set an analog input voltage",
            "description": "Simulate a potentiometer or analog sensor on an analog input pin. Pass value 0-1023 (10-bit ADC reading at 5 V), or volts 0-5 (e.g. 2.5). On Arduino Uno A0 is analog channel 0 and pin 14. The level persists for future runs.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "session": session_property(),
                    "pin": pin_schema("Analog pin name or number: \"A0\", \"A1\", ... or the Arduino pin number (Uno A0 = 14)."),
                    "value": { "type": "number", "minimum": 0, "maximum": 1023, "description": "10-bit ADC reading (0-1023) produced by 5 V * value / 1023." },
                    "volts": { "type": "number", "minimum": 0, "maximum": 5, "description": "Input voltage in volts (0-5), alternative to value." },
                    "microvolts": { "type": "number", "minimum": 0, "description": "Raw input voltage in microvolts (alternative to value/volts)." }
                },
                "required": ["pin"]
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false }
        }),
        json!({
            "name": "sim_serial_send",
            "title": "Send data to Serial RX",
            "description": "Queue text on the simulated Serial receive line, as if typed into the Serial Monitor. The sketch receives it during subsequent sim_run calls (after Serial.begin()). Use newline=true or include \\n when the sketch reads complete lines. Read the reply via sim_run's serial_new, sim_get_serial or sim_get_state.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "session": session_property(),
                    "data": { "type": "string", "description": "Text to send to the sketch, e.g. \"LED ON\\n\"." },
                    "newline": { "type": "boolean", "description": "Append a newline (\\n) to `data`. Default false." }
                },
                "required": ["data"]
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": false, "openWorldHint": false }
        }),
        json!({
            "name": "sim_screenshot",
            "title": "Capture simulated display(s) as PNG",
            "description": "Return PNG image(s) of the simulated display(s) plus JSON metadata. SSD1306 OLEDs (I2C 0x3C/0x3D) are rendered pixel-exactly; HD44780 LCDs include their visible `text` rows in the metadata. The images are attached as MCP image content blocks after the metadata text. If no display is found, run longer so the sketch initializes it, or use sim_attach_display for SH1106 / non-default LCDs.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "session": session_property(),
                    "display": { "anyOf": [{ "type": "integer" }, { "type": "string" }], "description": "Optional selector: 0-based display index, I2C address such as \"0x3C\", or type (ssd1306, sh1106, hd44780, lcd). Default: every attached display." },
                    "scale": { "type": "integer", "minimum": 1, "maximum": 12, "description": "Nearest-neighbour upscale factor for crisp pixels. Default 4 for OLED, 8 for LCD." },
                    "save_path": { "type": "string", "description": "Optional path to also write the PNG to disk (with multiple displays, -1, -2... is inserted before the extension)." }
                }
            },
            "annotations": { "readOnlyHint": true, "openWorldHint": false }
        }),
        json!({
            "name": "sim_get_state",
            "title": "Inspect full simulation state",
            "description": "Full snapshot of a session without image data: simulated time, stop reason/fault, MCU and compile info, all driven digital outputs, PWM duties, injected inputs, display metadata (including LCD text), recent Serial output, edge counts and recent output transitions.",
            "inputSchema": { "type": "object", "properties": { "session": session_property() } },
            "annotations": { "readOnlyHint": true, "openWorldHint": false }
        }),
        json!({
            "name": "sim_get_serial",
            "title": "Read Serial output",
            "description": "Read the captured Serial (UART/USB) output text from a session. Use max_chars to tail only the most recent characters, and clear=true to empty the buffer after reading. sim_run already returns output produced during that run.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "session": session_property(),
                    "max_chars": { "type": "integer", "minimum": 1, "description": "Return at most this many of the most recent characters (default 8000)." },
                    "clear": { "type": "boolean", "description": "Clear the serial buffer after returning the text (default false)." }
                }
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": false, "openWorldHint": false }
        }),
        json!({
            "name": "sim_attach_display",
            "title": "Attach a display controller explicitly",
            "description": "Attach or replace an I2C display controller on the session. Use before running for SH1106 OLEDs (type \"sh1106\") or 20x4 LCDs (type \"lcd2004\" or cols/rows), or to override an auto-detected SSD1306/16x2 LCD. SSD1306 128x64 and 16x2 HD44780 at 0x27 are auto-detected, so this is only needed for other configurations. If the firmware already initialized the display, call sim_reset and run again.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "session": session_property(),
                    "type": { "type": "string", "enum": ["ssd1306", "sh1106", "hd44780", "lcd2004"], "description": "Controller type: ssd1306 (128x64 or 128x32), sh1106 (132-column controller, 128x64 visible), hd44780 (HD44780 + PCF8574 LCD), lcd2004 (20x4 LCD)." },
                    "address": { "anyOf": [{ "type": "string" }, { "type": "integer" }], "description": "I2C address: 0x3C/0x3D for OLEDs (default 0x3C), 0x27/0x3F for PCF8574 LCDs (default 0x27)." },
                    "width": { "type": "integer", "description": "OLED width (only 128 is supported)." },
                    "height": { "type": "integer", "description": "OLED height (64 or 32)." },
                    "cols": { "type": "integer", "description": "LCD columns (8-40, default 16)." },
                    "rows": { "type": "integer", "description": "LCD rows (1-4, default 2; 4 for lcd2004)." }
                },
                "required": ["type"]
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false }
        }),
        json!({
            "name": "sim_reset",
            "title": "Reset and reboot the simulated MCU",
            "description": "Reset the emulated MCU: RAM, timers, pins and simulated time restart from 0 while flash (the compiled sketch), current input levels and the serial log (unless clear_serial=true) are kept. Display controllers keep their state until the sketch re-initializes them.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "session": session_property(),
                    "clear_serial": { "type": "boolean", "description": "Also clear captured Serial output (default false)." }
                }
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": false, "openWorldHint": false }
        }),
        json!({
            "name": "sim_stop",
            "title": "Stop and remove a simulation session",
            "description": "Stop a simulation session and free its emulated MCU/display state. Returns the remaining active sessions.",
            "inputSchema": { "type": "object", "properties": { "session": session_property() } },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false }
        }),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::ManagerOptions;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn test_server() -> McpServer {
        let dir = std::env::temp_dir().join(format!(
            "duino-ride-mcp-test-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = fs::create_dir_all(&dir);
        McpServer::new(SimManager::new(ManagerOptions {
            config_dir: Some(dir.join("cfg")),
            workspace: Some(dir.clone()),
            cli: None,
            cli_config: None,
            cli_config_dir: None,
        }))
    }

    #[test]
    fn initialize_advertises_tools_and_instructions() {
        let mut server = test_server();
        let response = server
            .handle(json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": { "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "test", "version": "1"} }
            }))
            .unwrap();
        assert_eq!(response["id"], 1);
        assert_eq!(response["result"]["protocolVersion"], "2025-06-18");
        assert_eq!(response["result"]["serverInfo"]["name"], SERVER_NAME);
        assert!(response["result"]["capabilities"]["tools"].is_object());
        assert!(response["result"]["instructions"]
            .as_str()
            .unwrap()
            .contains("sim_start"));
        // Notifications get no response.
        assert!(server
            .handle(json!({"jsonrpc":"2.0","method":"notifications/initialized"}))
            .is_none());
    }

    #[test]
    fn tools_list_contains_expected_tools_and_schemas() {
        let mut server = test_server();
        let response = server
            .handle(json!({"jsonrpc":"2.0","id":"abc","method":"tools/list"}))
            .unwrap();
        let tools = response["result"]["tools"].as_array().unwrap();
        let names: Vec<&str> = tools.iter().filter_map(|t| t["name"].as_str()).collect();
        for expected in tool_names() {
            assert!(names.contains(&expected), "missing tool {expected}");
        }
        assert_eq!(names.len(), tool_names().len());
        for tool in tools {
            assert!(tool["description"].as_str().unwrap().len() > 40);
            assert_eq!(tool["inputSchema"]["type"], "object");
            assert!(tool["inputSchema"]["properties"].is_object());
        }
        let screenshot = tools
            .iter()
            .find(|t| t["name"] == "sim_screenshot")
            .unwrap();
        assert!(screenshot["description"].as_str().unwrap().contains("PNG"));
    }

    #[test]
    fn errors_and_unknown_methods_use_jsonrpc_codes() {
        let mut server = test_server();
        let parse = server.handle_json_line("{not json").unwrap();
        let parsed: Value = serde_json::from_str(&parse).unwrap();
        assert_eq!(parsed["error"]["code"], -32700);

        let unknown = server
            .handle(json!({"jsonrpc":"2.0","id":7,"method":"does/not/exist"}))
            .unwrap();
        assert_eq!(unknown["error"]["code"], -32601);

        let unknown_tool = server
            .handle(json!({"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"nope","arguments":{}}}))
            .unwrap();
        assert_eq!(unknown_tool["error"]["code"], -32602);
        assert!(unknown_tool["error"]["data"]["available_tools"].is_array());

        let ping = server
            .handle(json!({"jsonrpc":"2.0","id":9,"method":"ping"}))
            .unwrap();
        assert_eq!(ping["result"], json!({}));
    }

    #[test]
    fn info_tool_and_sim_run_without_session_return_useful_results() {
        let mut server = test_server();
        let info = server
            .handle(json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"duino_ride_info","arguments":{}}}))
            .unwrap();
        assert_eq!(info["result"]["isError"], false);
        let text = info["result"]["content"][0]["text"].as_str().unwrap();
        let parsed: Value = serde_json::from_str(text).unwrap();
        assert_eq!(parsed["server"], "duino-ride-mcp");
        assert!(parsed["simulator"]["supported_boards"].is_array());
        assert!(parsed["simulator"]["displays"].is_array());
        assert!(parsed["active_sessions"].as_array().unwrap().is_empty());

        let run = server
            .handle(json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"sim_run","arguments":{"ms":100}}}))
            .unwrap();
        assert_eq!(run["result"]["isError"], true);
        let text = run["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("No active simulation session"));
    }

    #[test]
    fn screenshot_paths_number_multiple_displays() {
        let paths = screenshot_paths(Path::new("shots/out.png"), 3);
        assert_eq!(
            paths,
            vec![
                PathBuf::from("shots/out-1.png"),
                PathBuf::from("shots/out-2.png"),
                PathBuf::from("shots/out-3.png"),
            ]
        );
        assert_eq!(
            screenshot_paths(Path::new("one.png"), 1),
            vec![PathBuf::from("one.png")]
        );
    }
}
