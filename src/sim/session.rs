//! Simulation sessions: compile/load firmware into an emulated AVR, run it in
//! simulated time, inject inputs, and observe outputs and displays.

use super::board::{self, BoardSpec};
use super::bus::{DisplayBus, DisplayRequest};
use super::display::DisplayCapture;
use crate::cli::{self, Cli};
use crate::model::CompileOptions;
use crate::settings::{self, Settings};
use litz_avr::{Machine, Stop};
use serde::Serialize;
use serde_json::{json, Map, Value};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

/// Peripheral advance batch used with the vendored core's `run_batched`.
/// 32 cycles is 2 microseconds at 16 MHz: fast (about 15x the per-instruction
/// peripheral clock path) while keeping timer/UART jitter negligible.
const BATCH_CYCLES: u32 = 32;
/// Serial ring buffer kept per session.
const MAX_SERIAL_BYTES: usize = 256 * 1024;
/// Serial text returned inline by `sim_run` / `sim_get_state`.
const INLINE_SERIAL_CHARS: usize = 16_000;
/// Most recent GPIO transitions kept for inspection.
const MAX_RECENT_EDGES: usize = 128;
/// Upper bound for one `sim_run` call.
const MAX_RUN_MS: f64 = 600_000.0;

#[derive(Debug, Clone)]
pub struct SimError {
    pub message: String,
    pub data: Option<Value>,
}

impl SimError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            data: None,
        }
    }

    pub fn with_data(message: impl Into<String>, data: Value) -> Self {
        Self {
            message: message.into(),
            data: Some(data),
        }
    }
}

impl std::fmt::Display for SimError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for SimError {}

// ---------------------------------------------------------------------------
// Compile helpers
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize)]
pub struct MemorySummary {
    pub name: String,
    pub size: u64,
    pub max_size: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct DiagnosticSummary {
    pub severity: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub column: Option<u32>,
}

#[derive(Clone, Debug, Serialize)]
pub struct CompileSummary {
    pub success: bool,
    pub fqbn: String,
    pub sketch: Option<String>,
    pub build_dir: Option<String>,
    pub firmware_hex: Option<String>,
    pub memory: Vec<MemorySummary>,
    pub diagnostics: Vec<DiagnosticSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub log_tail: Option<String>,
}

fn absolute_display_path(path: &Path) -> String {
    let p = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(path))
            .unwrap_or_else(|_| path.to_path_buf())
    };
    p.to_string_lossy().into_owned()
}

fn tail_chars(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_owned();
    }
    text.chars().skip(count - max_chars).collect()
}

fn round_to(value: f64, decimals: i32) -> f64 {
    let factor = 10f64.powi(decimals);
    (value * factor).round() / factor
}

fn env_nonempty(key: &str) -> Option<String> {
    std::env::var(key)
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

fn sanitize_build_name(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
            out.push(c.to_ascii_lowercase());
        } else {
            out.push('_');
        }
    }
    if out.is_empty() {
        out.push_str("sketch");
    }
    out.truncate(64);
    out
}

fn find_firmware_hex(build_dir: &Path, sketch_dir: &Path) -> Option<PathBuf> {
    let name = sketch_dir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())?;
    let preferred = build_dir.join(format!("{name}.ino.hex"));
    if preferred.is_file() {
        return Some(preferred);
    }
    let entries = fs::read_dir(build_dir).ok()?;
    let mut fallback = None;
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let file_name = entry.file_name().to_string_lossy().into_owned();
        if file_name.ends_with(".ino.hex") {
            return Some(path);
        }
        if file_name.ends_with(".hex") && fallback.is_none() {
            fallback = Some(path);
        }
    }
    fallback
}

// ---------------------------------------------------------------------------
// Events and small state structs
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
enum SessionEvent {
    Pin {
        at_cycles: u64,
        pin: u8,
        high: bool,
    },
    Analog {
        at_cycles: u64,
        pin: u8,
        channel: u8,
        microvolts: u32,
        raw: f64,
    },
    Serial {
        at_cycles: u64,
        data: Vec<u8>,
    },
}

impl SessionEvent {
    fn at_cycles(&self) -> u64 {
        match self {
            SessionEvent::Pin { at_cycles, .. }
            | SessionEvent::Analog { at_cycles, .. }
            | SessionEvent::Serial { at_cycles, .. } => *at_cycles,
        }
    }
}

#[derive(Clone, Debug)]
struct AnalogState {
    arduino_pin: u8,
    channel: u8,
    microvolts: u32,
    raw: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct EdgeRecord {
    pub at_ms: f64,
    pub pin: u8,
    pub label: String,
    pub host_pin: u8,
    pub high: bool,
}

#[derive(Clone, Debug, Default)]
struct OutputsSnapshot {
    digital: Vec<(u8, bool)>,
    pwm: Vec<(u8, f64)>,
}

// ---------------------------------------------------------------------------
// Session
// ---------------------------------------------------------------------------

pub struct Session {
    pub id: String,
    pub board: &'static BoardSpec,
    pub fqbn: String,
    pub sketch: Option<PathBuf>,
    pub firmware: PathBuf,
    pub compile: Option<CompileSummary>,
    pub machine: Machine,
    pub bus: Rc<RefCell<DisplayBus>>,
    serial: VecDeque<u8>,
    pub serial_total: u64,
    serial_dropped: u64,
    edge_counts: BTreeMap<u8, u64>,
    last_edges: VecDeque<EdgeRecord>,
    inputs_digital: BTreeMap<u8, bool>,
    inputs_analog: BTreeMap<u8, AnalogState>,
    pub stop: String,
    pub fault: Option<String>,
    pub runs: u64,
    pub resets: u64,
    pub created_at_ms: u64,
}

impl Session {
    fn install_callbacks(machine: &mut Machine, bus: &Rc<RefCell<DisplayBus>>) {
        let gpio_bus = bus.clone();
        machine.set_gpio_callback(Box::new(move |pin, high| {
            if let Ok(mut bus) = gpio_bus.try_borrow_mut() {
                bus.set_pin(pin, high);
            }
        }));
        let write_bus = bus.clone();
        machine.set_i2c_write_callback(Box::new(move |addr, bytes| {
            if let Ok(mut bus) = write_bus.try_borrow_mut() {
                bus.i2c_write(addr, bytes);
            }
        }));
        let read_bus = bus.clone();
        machine.set_i2c_read_callback(Box::new(move |addr, len| match read_bus.try_borrow_mut() {
            Ok(mut bus) => bus.i2c_read(addr, len),
            Err(_) => 0xFF,
        }));
    }

    pub fn clock_hz(&self) -> u64 {
        self.board.device.cpu_hz
    }

    pub fn elapsed_ms(&self) -> f64 {
        (self.machine.cycles() as f64) * 1000.0 / (self.board.device.cpu_hz as f64)
    }

    // ---- Inputs -----------------------------------------------------------

    pub fn set_digital(&mut self, pin_value: &Value, high: bool) -> Result<Value, String> {
        let pin = self.board.parse_pin_value(pin_value)?;
        let host = self.board.host_pin(pin).ok_or_else(|| {
            format!(
                "{} is an analog-only pin on {} and cannot be used as a digital input",
                self.board.pin_label(pin),
                self.board.name
            )
        })?;
        self.inputs_digital.insert(pin, high);
        self.machine.set_input(host, high);
        Ok(json!({
            "session": self.id,
            "pin": pin,
            "label": self.board.pin_label(pin),
            "host_pin": host,
            "high": high,
        }))
    }

    pub fn set_analog_value(
        &mut self,
        pin_value: &Value,
        value: Option<f64>,
        volts: Option<f64>,
        microvolts: Option<f64>,
    ) -> Result<Value, String> {
        let (arduino_pin, channel) = self.board.parse_analog_pin(pin_value)?;
        let (microvolts, raw) = analog_from_inputs(value, volts, microvolts)?;
        self.apply_analog(arduino_pin, channel, microvolts, raw);
        Ok(json!({
            "session": self.id,
            "pin": self.analog_label(arduino_pin),
            "arduino_pin": arduino_pin,
            "channel": channel,
            "value": raw.round() as u32,
            "volts": round_to(f64::from(microvolts) / 1_000_000.0, 3),
        }))
    }

    fn analog_label(&self, arduino_pin: u8) -> String {
        if self.board.analog_count > 0
            && arduino_pin >= self.board.analog_base
            && arduino_pin < self.board.analog_base + self.board.analog_count
        {
            self.board
                .analog_pin_name(arduino_pin - self.board.analog_base)
        } else {
            self.board.pin_label(arduino_pin)
        }
    }

    fn apply_analog(&mut self, arduino_pin: u8, channel: u8, microvolts: u32, raw: f64) {
        self.machine.set_analog_input(channel, microvolts);
        self.inputs_analog.insert(
            arduino_pin,
            AnalogState {
                arduino_pin,
                channel,
                microvolts,
                raw,
            },
        );
    }

    pub fn serial_send(&mut self, data: &[u8]) -> Value {
        self.machine.write_console(data);
        json!({
            "session": self.id,
            "bytes_queued": data.len(),
            "note": "Bytes are queued on the emulated Serial RX line; run the simulation (sim_run) so the sketch can read and react to them.",
        })
    }

    // ---- Displays ---------------------------------------------------------

    pub fn attach_display(&mut self, request: &DisplayRequest) -> Result<Value, String> {
        let info = self.bus.borrow_mut().attach(request)?;
        Ok(info)
    }

    pub fn capture(
        &self,
        which: Option<&Value>,
        scale: Option<u32>,
    ) -> Result<Vec<DisplayCapture>, SimError> {
        self.bus
            .borrow()
            .captures(which, scale)
            .map_err(SimError::new)
    }

    // ---- Serial -----------------------------------------------------------

    fn append_serial(&mut self, bytes: &[u8]) {
        self.serial_total += bytes.len() as u64;
        for &byte in bytes {
            if self.serial.len() >= MAX_SERIAL_BYTES {
                self.serial.pop_front();
                self.serial_dropped += 1;
            }
            self.serial.push_back(byte);
        }
    }

    fn serial_string(&self) -> String {
        let bytes: Vec<u8> = self.serial.iter().copied().collect();
        String::from_utf8_lossy(&bytes).into_owned()
    }

    pub fn serial_result(&mut self, max_chars: usize, clear: bool) -> Value {
        let full = self.serial_string();
        let total_bytes = self.serial_total;
        let dropped = self.serial_dropped;
        let max_chars = max_chars.clamp(1, 1_000_000);
        let truncated = full.chars().count() > max_chars;
        let text = tail_chars(&full, max_chars);
        if clear {
            self.serial.clear();
            self.serial_total = 0;
            self.serial_dropped = 0;
        }
        json!({
            "session": self.id,
            "serial": text,
            "truncated": truncated,
            "total_bytes": total_bytes,
            "older_bytes_dropped": dropped,
            "cleared": clear,
        })
    }

    // ---- Outputs ----------------------------------------------------------

    fn snapshot_outputs(&self) -> OutputsSnapshot {
        let gpio = &self.machine.peripherals().gpio;
        let mut digital = Vec::new();
        let mut seen_hosts = BTreeSet::new();
        for pin in 0..=self.board.max_pin {
            let Some(host) = self.board.host_pin(pin) else {
                continue;
            };
            if !seen_hosts.insert(host) {
                continue;
            }
            let Some((port, bit)) = self.board.device.port_of_pin(host) else {
                continue;
            };
            if let Some(high) = gpio.driven_level(port, bit) {
                digital.push((pin, high));
            }
        }
        let mut pwm: Vec<(u8, f64)> = Vec::new();
        for (host, duty) in self.machine.pwm_duties() {
            if let Some(pin) = self.board.arduino_pin(host) {
                if !pwm.iter().any(|(p, _)| *p == pin) {
                    pwm.push((pin, duty.clamp(0.0, 1.0)));
                }
            }
        }
        pwm.sort_by(|a, b| a.0.cmp(&b.0));
        OutputsSnapshot { digital, pwm }
    }

    fn digital_json(&self, digital: &[(u8, bool)], pwm: &[(u8, f64)]) -> Vec<Value> {
        digital
            .iter()
            .map(|&(pin, high)| {
                let mut obj = Map::new();
                obj.insert("pin".into(), json!(pin));
                obj.insert("label".into(), json!(self.board.pin_label(pin)));
                obj.insert("high".into(), json!(high));
                if let Some((_, duty)) = pwm.iter().find(|(p, _)| *p == pin) {
                    obj.insert("pwm_duty".into(), json!(round_to(*duty, 4)));
                }
                Value::Object(obj)
            })
            .collect()
    }

    fn pwm_json(&self, pwm: &[(u8, f64)]) -> Vec<Value> {
        pwm.iter()
            .map(|&(pin, duty)| {
                json!({
                    "pin": pin,
                    "label": self.board.pin_label(pin),
                    "duty": round_to(duty, 4),
                    "percent": round_to(duty * 100.0, 1),
                })
            })
            .collect()
    }

    fn inputs_json(&self) -> Value {
        let digital: Vec<Value> = self
            .inputs_digital
            .iter()
            .map(|(&pin, &high)| {
                json!({
                    "pin": pin,
                    "label": self.board.pin_label(pin),
                    "high": high,
                })
            })
            .collect();
        let analog: Vec<Value> = self
            .inputs_analog
            .values()
            .map(|state| {
                json!({
                    "pin": self.analog_label(state.arduino_pin),
                    "arduino_pin": state.arduino_pin,
                    "channel": state.channel,
                    "value": state.raw.round() as u32,
                    "volts": round_to(f64::from(state.microvolts) / 1_000_000.0, 3),
                })
            })
            .collect();
        json!({
            "digital": digital,
            "analog": analog,
        })
    }

    fn outputs_json(&self) -> Value {
        let snapshot = self.snapshot_outputs();
        json!({
            "digital": self.digital_json(&snapshot.digital, &snapshot.pwm),
            "pwm": self.pwm_json(&snapshot.pwm),
            "inputs": self.inputs_json(),
        })
    }

    fn displays_json(&self) -> Value {
        Value::Array(self.bus.borrow().summaries())
    }

    // ---- Run loop ---------------------------------------------------------

    fn parse_high(value: &Value) -> Result<bool, String> {
        match value {
            Value::Bool(b) => Ok(*b),
            Value::Number(n) => {
                if let Some(v) = n.as_f64() {
                    if !v.is_finite() {
                        return Err("input level must be finite".to_owned());
                    }
                    Ok(v != 0.0)
                } else {
                    Err("input level must be a number or boolean".to_owned())
                }
            }
            Value::String(s) => match s.trim().to_ascii_lowercase().as_str() {
                "high" | "1" | "true" | "on" | "h" => Ok(true),
                "low" | "0" | "false" | "off" | "l" => Ok(false),
                other => Err(format!(
                    "invalid logic level `{other}` (use true/false, 1/0, \"HIGH\"/\"LOW\")"
                )),
            },
            _ => Err("input level must be true/false, 1/0 or \"HIGH\"/\"LOW\"".to_owned()),
        }
    }

    fn parse_event(&self, value: &Value, index: usize) -> Result<SessionEvent, String> {
        let context = |msg: String| format!("events[{index}]: {msg}");
        let obj = value
            .as_object()
            .ok_or_else(|| context("each event must be a JSON object".to_owned()))?;
        let at_ms = obj
            .get("at_ms")
            .or_else(|| obj.get("after_ms"))
            .and_then(Value::as_f64)
            .ok_or_else(|| {
                context(
                    "missing numeric `at_ms` (milliseconds from the start of this sim_run)"
                        .to_owned(),
                )
            })?;
        if !at_ms.is_finite() || at_ms < 0.0 {
            return Err(context("`at_ms` must be a finite number >= 0".to_owned()));
        }
        let start_cycles = self.machine.cycles();
        let at_cycles = start_cycles
            + (at_ms * self.board.device.cpu_hz as f64 / 1000.0)
                .round()
                .max(0.0) as u64;
        let action = obj
            .get("action")
            .or_else(|| obj.get("type"))
            .and_then(Value::as_str)
            .map(|s| s.trim().to_ascii_lowercase());

        let has_serial = obj.contains_key("serial")
            || (obj.contains_key("data")
                && !obj.contains_key("pin")
                && !obj.contains_key("analog"));
        let is_analog = obj.contains_key("analog") || obj.contains_key("volts");
        let kind = match action.as_deref() {
            Some("pin") | Some("digital") => "pin",
            Some("analog") => "analog",
            Some("serial") => "serial",
            Some(other) => {
                return Err(context(format!(
                    "unknown action `{other}` (use pin, analog or serial)"
                )));
            }
            None => {
                if has_serial {
                    "serial"
                } else if is_analog {
                    "analog"
                } else if obj.contains_key("pin") {
                    "pin"
                } else {
                    return Err(context(
                        "cannot tell the event kind; set \"action\": \"pin\", \"analog\" or \"serial\""
                            .to_owned(),
                    ));
                }
            }
        };

        match kind {
            "pin" => {
                let pin_value = obj
                    .get("pin")
                    .ok_or_else(|| context("pin event needs a `pin`".to_owned()))?;
                let pin = self.board.parse_pin_value(pin_value).map_err(&context)?;
                let high = if let Some(h) = obj.get("high") {
                    Self::parse_high(h).map_err(&context)?
                } else if let Some(level) = obj.get("level") {
                    Self::parse_high(level).map_err(&context)?
                } else {
                    return Err(context(
                        "pin event needs `high` (true/false) or `level`".to_owned(),
                    ));
                };
                Ok(SessionEvent::Pin {
                    at_cycles,
                    pin,
                    high,
                })
            }
            "analog" => {
                let pin_value = obj
                    .get("analog")
                    .or_else(|| obj.get("pin"))
                    .ok_or_else(|| {
                        context(
                            "analog event needs `pin` or `analog` (for example \"A0\")".to_owned(),
                        )
                    })?;
                let (pin, channel) = self.board.parse_analog_pin(pin_value).map_err(&context)?;
                let value = obj.get("value").and_then(Value::as_f64);
                let volts = obj.get("volts").and_then(Value::as_f64);
                let microvolts = obj.get("microvolts").and_then(Value::as_f64);
                if obj.get("value").is_some_and(|v| v.as_f64().is_none())
                    || obj.get("volts").is_some_and(|v| v.as_f64().is_none())
                {
                    return Err(context(
                        "analog event `value`/`volts` must be numbers".to_owned(),
                    ));
                }
                let (microvolts, raw) =
                    analog_from_inputs(value, volts, microvolts).map_err(&context)?;
                Ok(SessionEvent::Analog {
                    at_cycles,
                    pin,
                    channel,
                    microvolts,
                    raw,
                })
            }
            "serial" => {
                let data = if let Some(s) = obj.get("serial").and_then(Value::as_str) {
                    s.as_bytes().to_vec()
                } else if let Some(s) = obj.get("data").and_then(Value::as_str) {
                    s.as_bytes().to_vec()
                } else if let Some(arr) = obj.get("bytes").and_then(Value::as_array) {
                    arr.iter()
                        .map(|v| {
                            v.as_u64()
                                .filter(|b| *b <= 255)
                                .map(|b| b as u8)
                                .ok_or_else(|| {
                                    context("serial event `bytes` must contain 0-255".to_owned())
                                })
                        })
                        .collect::<Result<Vec<u8>, String>>()?
                } else {
                    return Err(context(
                        "serial event needs `serial` or `data` text (or a `bytes` array)"
                            .to_owned(),
                    ));
                };
                Ok(SessionEvent::Serial { at_cycles, data })
            }
            _ => unreachable!(),
        }
    }

    fn apply_event(&mut self, event: &SessionEvent) {
        match event {
            SessionEvent::Pin { pin, high, .. } => {
                if let Some(host) = self.board.host_pin(*pin) {
                    self.inputs_digital.insert(*pin, *high);
                    self.machine.set_input(host, *high);
                }
            }
            SessionEvent::Analog {
                pin,
                channel,
                microvolts,
                raw,
                ..
            } => {
                self.apply_analog(*pin, *channel, *microvolts, *raw);
            }
            SessionEvent::Serial { data, .. } => {
                self.machine.write_console(data);
            }
        }
    }

    fn drain_io(&mut self, serial_new: &mut Vec<u8>, touched: &mut BTreeSet<u8>) {
        let bytes = self.machine.take_console();
        if !bytes.is_empty() {
            serial_new.extend_from_slice(&bytes);
            self.append_serial(&bytes);
        }
        let edges = self.machine.take_outputs();
        if edges.is_empty() {
            return;
        }
        let pwm_pins: Vec<u8> = self
            .machine
            .pwm_duties()
            .into_iter()
            .filter_map(|(host, _)| self.board.arduino_pin(host))
            .collect();
        let now_ms = self.elapsed_ms();
        for (host, high) in edges {
            let Some(pin) = self.board.arduino_pin(host) else {
                continue;
            };
            *self.edge_counts.entry(pin).or_insert(0) += 1;
            touched.insert(pin);
            // PWM pins toggle at hundreds of hertz; keep edge history useful
            // by excluding them from the recent-transition list.
            if pwm_pins.contains(&pin) {
                continue;
            }
            if self.last_edges.len() >= MAX_RECENT_EDGES {
                self.last_edges.pop_front();
            }
            self.last_edges.push_back(EdgeRecord {
                at_ms: round_to(now_ms, 3),
                pin,
                label: self.board.pin_label(pin),
                host_pin: host,
                high,
            });
        }
    }

    /// Runs the firmware for `ms` simulated milliseconds, applying scheduled
    /// input events on the way.
    pub fn run(&mut self, ms: f64, raw_events: &[Value]) -> Result<Value, SimError> {
        if !ms.is_finite() || ms < 0.0 {
            return Err(SimError::new("`ms` must be a finite number >= 0"));
        }
        if ms > MAX_RUN_MS {
            return Err(SimError::new(format!(
                "`ms` is limited to {MAX_RUN_MS:.0} simulated milliseconds per sim_run call"
            )));
        }
        let clock = self.board.device.cpu_hz as f64;
        let start_cycles = self.machine.cycles();
        let target_cycles = start_cycles + (ms * clock / 1000.0).round().max(0.0) as u64;
        let mut events: Vec<SessionEvent> = Vec::with_capacity(raw_events.len());
        for (index, raw) in raw_events.iter().enumerate() {
            events.push(self.parse_event(raw, index).map_err(SimError::new)?);
        }
        events.sort_by_key(SessionEvent::at_cycles);

        let chunk_cycles = (clock / 1000.0).round().max(1.0) as u64; // 1 ms
        let mut serial_new: Vec<u8> = Vec::new();
        let mut touched: BTreeSet<u8> = BTreeSet::new();
        let mut processed = 0usize;
        let mut stop_label = "budget".to_owned();

        loop {
            let mut current = self.machine.cycles();
            // Apply every event that is due at or before the current cycle.
            while processed < events.len() && events[processed].at_cycles() <= current {
                self.apply_event(&events[processed]);
                processed += 1;
                current = self.machine.cycles();
            }
            if let Some(fault) = self.machine.fault() {
                self.fault = Some(format!("{fault:?}"));
                stop_label = "trap".to_owned();
                break;
            }
            if current >= target_cycles {
                break;
            }
            if processed >= events.len() && current >= target_cycles {
                break;
            }
            // Run up to the next event, the end of the requested window, or
            // one millisecond, whichever comes first.
            let mut boundary = target_cycles.min(current.saturating_add(chunk_cycles));
            if processed < events.len() {
                let next_event = events[processed].at_cycles();
                if next_event > current {
                    boundary = boundary.min(next_event);
                }
            }
            if boundary <= current {
                // Overshoot from the previous instruction batch already put
                // us past the boundary; loop to apply due events.
                continue;
            }
            let budget = boundary - current;
            let stop = self.machine.run_batched(budget, BATCH_CYCLES);
            self.drain_io(&mut serial_new, &mut touched);
            let now_cycles = self.machine.cycles();
            match stop {
                Stop::Budget => {
                    if now_cycles == current && boundary > current {
                        // Defensive: no progress should not happen with Budget.
                        break;
                    }
                }
                Stop::Idle => {
                    stop_label = "idle".to_owned();
                    break;
                }
                Stop::Halted => {
                    stop_label = "halted".to_owned();
                    break;
                }
                Stop::Trap => {
                    stop_label = "trap".to_owned();
                    self.fault = self.machine.fault().map(|f| format!("{f:?}"));
                    break;
                }
            }
        }
        self.drain_io(&mut serial_new, &mut touched);
        let end_cycles = self.machine.cycles();
        if self.machine.fault().is_some() {
            stop_label = "trap".to_owned();
            self.fault = self.machine.fault().map(|f| format!("{f:?}"));
        }
        self.stop = stop_label.clone();
        self.runs += 1;

        let output = self.snapshot_outputs();
        let digital_map: BTreeMap<u8, bool> = output.digital.iter().copied().collect();
        let pwm_map: BTreeMap<u8, f64> = output.pwm.iter().copied().collect();
        let changed: Vec<Value> = touched
            .iter()
            .map(|pin| {
                json!({
                    "pin": pin,
                    "label": self.board.pin_label(*pin),
                    "driven": digital_map.contains_key(pin),
                    "high": digital_map.get(pin).copied(),
                    "pwm_duty": pwm_map.get(pin).map(|d| round_to(*d, 4)),
                })
            })
            .collect();

        let serial_new_text = String::from_utf8_lossy(&serial_new).into_owned();
        let serial_new_chars = serial_new_text.chars().count();
        let serial_new_truncated = serial_new_chars > INLINE_SERIAL_CHARS;
        let serial_new_inline = if serial_new_truncated {
            tail_chars(&serial_new_text, INLINE_SERIAL_CHARS)
        } else {
            serial_new_text
        };

        let mut result = Map::new();
        result.insert("session".into(), json!(self.id));
        result.insert(
            "ran_ms".into(),
            json!(round_to(
                (end_cycles.saturating_sub(start_cycles)) as f64 * 1000.0 / clock,
                3
            )),
        );
        result.insert("elapsed_ms".into(), json!(round_to(self.elapsed_ms(), 3)));
        result.insert("cycles".into(), json!(end_cycles));
        result.insert("stop".into(), json!(stop_label));
        result.insert("fault".into(), json!(self.fault));
        result.insert("serial_new".into(), json!(serial_new_inline));
        result.insert("serial_new_bytes".into(), json!(serial_new.len()));
        result.insert("serial_new_truncated".into(), json!(serial_new_truncated));
        result.insert("serial_total_bytes".into(), json!(self.serial_total));
        result.insert("events_processed".into(), json!(processed));
        result.insert("events_not_reached".into(), json!(events.len() - processed));
        result.insert("changed_outputs".into(), Value::Array(changed));
        result.insert(
            "outputs".into(),
            json!({
                "digital": self.digital_json(&output.digital, &output.pwm),
                "pwm": self.pwm_json(&output.pwm),
                "inputs": self.inputs_json(),
            }),
        );
        result.insert("displays".into(), self.displays_json());
        Ok(Value::Object(result))
    }

    // ---- Reset and state --------------------------------------------------

    pub fn reset(&mut self, clear_serial: bool) -> Value {
        self.machine.boot();
        // Re-apply external inputs: reset() clears the GPIO input latch.
        let digital: Vec<(u8, bool)> = self.inputs_digital.iter().map(|(&p, &h)| (p, h)).collect();
        for (pin, high) in digital {
            if let Some(host) = self.board.host_pin(pin) {
                self.machine.set_input(host, high);
            }
        }
        let analog: Vec<AnalogState> = self.inputs_analog.values().cloned().collect();
        for state in analog {
            self.machine
                .set_analog_input(state.channel, state.microvolts);
        }
        self.stop = "reset".to_owned();
        self.fault = None;
        self.edge_counts.clear();
        self.last_edges.clear();
        self.resets += 1;
        if clear_serial {
            self.serial.clear();
            self.serial_total = 0;
            self.serial_dropped = 0;
        }
        let mut state = self.state_json(0);
        if let Some(obj) = state.as_object_mut() {
            obj.insert("reset".into(), json!(true));
            obj.insert("clear_serial".into(), json!(clear_serial));
        }
        state
    }

    pub fn state_json(&self, serial_tail_chars: usize) -> Value {
        let full_serial = self.serial_string();
        let serial_chars = full_serial.chars().count();
        let serial_truncated = serial_chars > serial_tail_chars;
        let serial_text = if serial_truncated {
            tail_chars(&full_serial, serial_tail_chars)
        } else {
            full_serial
        };
        let recent_edges: Vec<Value> = self
            .last_edges
            .iter()
            .rev()
            .take(32)
            .map(|e| json!(e))
            .collect();
        let edge_counts: Map<String, Value> = self
            .edge_counts
            .iter()
            .map(|(pin, count)| (pin.to_string(), json!(count)))
            .collect();
        json!({
            "session": self.id,
            "board": self.board.name,
            "fqbn": self.fqbn,
            "mcu": self.board.device.name,
            "clock_hz": self.board.device.cpu_hz,
            "sketch": self.sketch.as_ref().map(|p| absolute_display_path(p)),
            "firmware": absolute_display_path(&self.firmware),
            "compile": self.compile,
            "elapsed_ms": round_to(self.elapsed_ms(), 3),
            "cycles": self.machine.cycles(),
            "pc": self.machine.pc_bytes(),
            "stop": self.stop,
            "fault": self.fault,
            "runs": self.runs,
            "resets": self.resets,
            "outputs": self.outputs_json(),
            "displays": self.displays_json(),
            "displays_attached": self.bus.borrow().summaries().len(),
            "serial": serial_text,
            "serial_total_bytes": self.serial_total,
            "serial_truncated": serial_truncated,
            "serial_older_bytes_dropped": self.serial_dropped,
            "edge_counts": Value::Object(edge_counts),
            "recent_output_edges": recent_edges,
            "simulator": {
                "avr_core": "litz-avr 0.17.0 (vendored core)",
                "peripheral_batch_cycles": BATCH_CYCLES,
                "serial_buffer_bytes": MAX_SERIAL_BYTES,
            },
        })
    }

    fn start_json(&self) -> Value {
        json!({
            "session": self.id,
            "board": self.board.name,
            "fqbn": self.fqbn,
            "mcu": self.board.device.name,
            "clock_hz": self.board.device.cpu_hz,
            "sketch": self.sketch.as_ref().map(|p| absolute_display_path(p)),
            "firmware": absolute_display_path(&self.firmware),
            "compile": self.compile,
            "elapsed_ms": 0.0,
            "stop": self.stop,
            "outputs": self.outputs_json(),
            "displays": self.displays_json(),
            "next_steps": "Call sim_run (for example {\"session\": \"<id>\", \"ms\": 1000}) to boot the sketch, then sim_screenshot / sim_get_state. Inject buttons with sim_set_pin or scheduled events, and analog values with sim_set_analog.",
        })
    }
}

fn analog_from_inputs(
    value: Option<f64>,
    volts: Option<f64>,
    microvolts: Option<f64>,
) -> Result<(u32, f64), String> {
    if let Some(uv) = microvolts {
        if !uv.is_finite() || !(0.0..=5_500_000.0).contains(&uv) {
            return Err("`microvolts` must be between 0 and 5,500,000 (0-5.5 V)".to_owned());
        }
        let raw = uv / 5_000_000.0 * 1023.0;
        return Ok((uv.round() as u32, raw.clamp(0.0, 1023.0)));
    }
    if let Some(v) = volts {
        if !v.is_finite() || !(0.0..=5.5).contains(&v) {
            return Err("`volts` must be between 0 and 5.5 (the ADC reference is 5 V)".to_owned());
        }
        let uv = (v * 1_000_000.0).round() as u32;
        return Ok((uv, (v / 5.0 * 1023.0).clamp(0.0, 1023.0)));
    }
    if let Some(v) = value {
        if !v.is_finite() || !(0.0..=1023.0).contains(&v) {
            return Err(
                "`value` must be between 0 and 1023 (10-bit ADC reading at 5 V)".to_owned(),
            );
        }
        let uv = (v / 1023.0 * 5_000_000.0).round() as u32;
        return Ok((uv, v));
    }
    Err("specify `value` (0-1023), `volts` (0-5) or `microvolts`".to_owned())
}

// ---------------------------------------------------------------------------
// Manager
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
pub struct ManagerOptions {
    pub config_dir: Option<PathBuf>,
    pub workspace: Option<PathBuf>,
    pub cli: Option<PathBuf>,
    pub cli_config: Option<PathBuf>,
    pub cli_config_dir: Option<PathBuf>,
}

#[derive(Clone, Debug, Default)]
pub struct StartRequest {
    pub name: Option<String>,
    pub sketch: Option<String>,
    pub firmware: Option<String>,
    pub fqbn: Option<String>,
    pub displays: Vec<DisplayRequest>,
}

pub struct SimManager {
    pub config_dir: PathBuf,
    pub workspace: Option<PathBuf>,
    pub sketchbook: PathBuf,
    pub settings: Settings,
    pub cli: Option<Cli>,
    pub cli_error: Option<String>,
    pub cli_config_description: String,
    pub build_root: PathBuf,
    pub sessions: BTreeMap<String, Session>,
    next_id: u64,
}

impl SimManager {
    pub fn new(options: ManagerOptions) -> Self {
        let config_dir = options
            .config_dir
            .clone()
            .filter(|p| !p.as_os_str().is_empty())
            .or_else(|| env_nonempty("ARDUINO_RIDE_CONFIG_DIR").map(PathBuf::from))
            .unwrap_or_else(settings::config_dir);
        let settings_file = config_dir.join("settings.json");
        let settings = Settings::load_or_default(&settings_file);
        let sketchbook = settings.sketchbook_path();
        let workspace = options
            .workspace
            .clone()
            .or_else(|| env_nonempty("ARDUINO_RIDE_MCP_WORKSPACE").map(PathBuf::from))
            .or_else(|| std::env::current_dir().ok());
        let build_root = config_dir.join("sim-build");

        // ---- Locate arduino-cli ------------------------------------------
        let mut cli_error: Option<String> = None;
        let cli_path: Option<PathBuf> = if let Some(explicit) = &options.cli {
            if explicit.is_file() {
                Some(explicit.clone())
            } else {
                cli_error = Some(format!(
                    "arduino-cli was not found at the path passed with --cli: {}",
                    explicit.display()
                ));
                None
            }
        } else {
            let preferred = env_nonempty("ARDUINO_CLI_PATH").or_else(|| {
                let s = settings.cli_path.trim();
                (!s.is_empty()).then(|| s.to_owned())
            });
            let found = cli::locate_cli(preferred.as_deref()).or_else(extra_locate_cli);
            if found.is_none() {
                cli_error = Some(
                    "arduino-cli was not found. Install Arduino Ride (which bundles it), put arduino-cli on PATH, pass --cli <path>, or set ARDUINO_CLI_PATH.".to_owned(),
                );
            }
            found
        };

        // ---- Resolve CLI configuration -----------------------------------
        let explicit_config = options
            .cli_config
            .clone()
            .or_else(|| env_nonempty("ARDUINO_RIDE_MCP_CLI_CONFIG").map(PathBuf::from))
            .or_else(|| env_nonempty("ARDUINO_RIDE_CLI_CONFIG").map(PathBuf::from));
        let explicit_dir = options
            .cli_config_dir
            .clone()
            .or_else(|| env_nonempty("ARDUINO_RIDE_MCP_CLI_CONFIG_DIR").map(PathBuf::from));
        let mut cli_config_description = "arduino-cli defaults".to_owned();
        let cli = cli_path.map(|path| {
            let mut c = Cli::new(path);
            if let Some(file) = &explicit_config {
                c = c.with_config_file(Some(file.clone()));
                cli_config_description = format!("config file {}", file.display());
            } else if let Some(dir) = &explicit_dir {
                c = c.with_config_dir(Some(dir.clone()));
                cli_config_description = format!("config dir {}", dir.display());
            } else {
                let settings_cfg = settings.cli_config_file.trim();
                let managed = config_dir.join("arduino-cli.yaml");
                if !settings_cfg.is_empty() && Path::new(settings_cfg).is_file() {
                    c = c.with_config_file(Some(PathBuf::from(settings_cfg)));
                    cli_config_description = format!("Arduino Ride config file {settings_cfg}");
                } else if managed.is_file() {
                    c = c.with_config_file(Some(managed.clone()));
                    cli_config_description =
                        format!("Arduino Ride config file {}", managed.display());
                }
            }
            c
        });

        Self {
            config_dir,
            workspace,
            sketchbook,
            settings,
            cli,
            cli_error,
            cli_config_description,
            build_root,
            sessions: BTreeMap::new(),
            next_id: 1,
        }
    }

    fn require_cli(&self) -> Result<&Cli, SimError> {
        self.cli.as_ref().ok_or_else(|| {
            SimError::with_data(
                self.cli_error
                    .clone()
                    .unwrap_or_else(|| "arduino-cli is not available".to_owned()),
                json!({
                    "hint": "The quick setup installs arduino-cli.exe next to Arduino Ride. You can also pass --cli <path>, set ARDUINO_CLI_PATH, or install arduino-cli 1.6+ on PATH."
                }),
            )
        })
    }

    fn resolve_board_input(
        &self,
        fqbn: Option<&str>,
    ) -> Result<(&'static BoardSpec, String), SimError> {
        let raw = match fqbn.map(str::trim).filter(|s| !s.is_empty()) {
            Some(s) => s.to_owned(),
            None => {
                let last = self.settings.last_fqbn.trim();
                if !last.is_empty() && board::resolve_board(last).is_ok() {
                    last.to_owned()
                } else {
                    "arduino:avr:uno".to_owned()
                }
            }
        };
        let expanded = board::expand_fqbn(&raw).map_err(|e| {
            SimError::with_data(e, json!({"supported_boards": board::supported_boards()}))
        })?;
        let spec = board::resolve_board(&expanded).map_err(|e| {
            SimError::with_data(e, json!({"supported_boards": board::supported_boards()}))
        })?;
        Ok((spec, expanded))
    }

    fn resolve_sketch_path(&self, input: &str) -> Result<PathBuf, String> {
        let raw = input.trim();
        if raw.is_empty() {
            return Err("sketch path is empty".to_owned());
        }
        let path = PathBuf::from(raw);
        let mut candidates: Vec<PathBuf> = Vec::new();
        if path.is_absolute() {
            candidates.push(path.clone());
        } else {
            if let Some(ws) = &self.workspace {
                candidates.push(ws.join(&path));
            }
            candidates.push(path.clone());
            candidates.push(self.sketchbook.join(&path));
            candidates.push(self.sketchbook.join("libraries").join(&path));
        }
        let found = candidates.iter().find(|p| p.exists()).cloned();
        let Some(found) = found else {
            let tried: Vec<String> = candidates
                .iter()
                .map(|p| absolute_display_path(p))
                .collect();
            return Err(format!(
                "Sketch not found: `{raw}`. Tried: {}",
                tried.join(", ")
            ));
        };
        let sketch_dir = if found.is_file() {
            if found
                .extension()
                .map(|e| e.eq_ignore_ascii_case("ino"))
                .unwrap_or(false)
            {
                found
                    .parent()
                    .map(Path::to_path_buf)
                    .ok_or_else(|| format!("`{}` has no parent folder", found.display()))?
            } else {
                return Err(format!(
                    "`{}` is a file but not an .ino sketch; pass the sketch folder or its .ino file",
                    found.display()
                ));
            }
        } else {
            found
        };
        let has_ino = fs::read_dir(&sketch_dir)
            .map_err(|e| format!("Cannot read sketch folder {}: {e}", sketch_dir.display()))?
            .filter_map(Result::ok)
            .any(|e| {
                e.path()
                    .extension()
                    .map(|x| x.eq_ignore_ascii_case("ino"))
                    .unwrap_or(false)
            });
        if !has_ino {
            return Err(format!(
                "`{}` does not contain an .ino sketch file",
                sketch_dir.display()
            ));
        }
        Ok(sketch_dir)
    }

    fn build_dir_for(&self, sketch_dir: &Path) -> PathBuf {
        let name = sketch_dir
            .file_name()
            .map(|n| sanitize_build_name(&n.to_string_lossy()))
            .unwrap_or_else(|| "sketch".to_owned());
        self.build_root.join(name)
    }

    /// Compiles a sketch without creating a simulation session.
    pub fn compile_sketch(
        &self,
        sketch: &str,
        fqbn: Option<&str>,
        board_options: BTreeMap<String, String>,
        clean: bool,
        warnings: Option<&str>,
    ) -> Result<CompileSummary, SimError> {
        let (_, expanded_fqbn) = self.resolve_board_input(fqbn)?;
        let cli = self.require_cli()?;
        let sketch_dir = self.resolve_sketch_path(sketch).map_err(SimError::new)?;
        let build_dir = self.build_dir_for(&sketch_dir);
        let warning_level = warnings
            .map(str::trim)
            .filter(|w| !w.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| {
                let w = self.settings.compile_warnings.trim();
                if w.is_empty() {
                    "Default".to_owned()
                } else {
                    w.to_owned()
                }
            });
        let opts = CompileOptions {
            sketch_dir: sketch_dir.clone(),
            fqbn: Some(expanded_fqbn.clone()),
            board_options,
            build_path: build_dir.clone(),
            verbose: false,
            clean,
            export_binaries: false,
            warnings: warning_level,
            port: None,
            programmer: None,
        };
        let outcome = cli.compile(&opts).map_err(|e| {
            SimError::with_data(
                format!("arduino-cli compile could not be started: {e}"),
                json!({
                    "sketch": absolute_display_path(&sketch_dir),
                    "fqbn": expanded_fqbn,
                }),
            )
        })?;
        let built = outcome.build_path.clone().unwrap_or(build_dir);
        let firmware = if outcome.success {
            find_firmware_hex(&built, &sketch_dir)
        } else {
            None
        };
        let memory: Vec<MemorySummary> = outcome
            .memory
            .iter()
            .map(|m| MemorySummary {
                name: m.name.clone(),
                size: m.size,
                max_size: m.max_size,
            })
            .collect();
        let diagnostics: Vec<DiagnosticSummary> = outcome
            .diagnostics
            .iter()
            .map(|d| DiagnosticSummary {
                severity: d.severity.to_string(),
                message: d.message.clone(),
                file: d.file.as_ref().map(|p| absolute_display_path(p)),
                line: d.line,
                column: d.column,
            })
            .collect();
        let log_tail = if outcome.success {
            None
        } else {
            Some(tail_chars(&outcome.log_text(), 6000))
        };
        Ok(CompileSummary {
            success: outcome.success,
            fqbn: expanded_fqbn,
            sketch: Some(absolute_display_path(&sketch_dir)),
            build_dir: Some(absolute_display_path(&built)),
            firmware_hex: firmware.map(|p| absolute_display_path(&p)),
            memory,
            diagnostics,
            log_tail,
        })
    }

    fn resolve_firmware_path(&self, input: &str) -> Result<PathBuf, String> {
        let raw = input.trim();
        if raw.is_empty() {
            return Err("firmware path is empty".to_owned());
        }
        let path = PathBuf::from(raw);
        let mut candidates = Vec::new();
        if path.is_absolute() {
            candidates.push(path.clone());
        } else {
            if let Some(ws) = &self.workspace {
                candidates.push(ws.join(&path));
            }
            candidates.push(path.clone());
        }
        let found = candidates.iter().find(|p| p.is_file()).cloned();
        let Some(found) = found else {
            return Err(format!(
                "Firmware file not found: `{raw}` (tried {})",
                candidates
                    .iter()
                    .map(|p| absolute_display_path(p))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        };
        if found
            .extension()
            .map(|e| e.eq_ignore_ascii_case("elf"))
            .unwrap_or(false)
        {
            return Err(format!(
                "`{}` is an ELF file; the simulator loads Intel HEX (.hex) or raw binary (.bin) images. Use the sketch's .ino.hex produced by arduino-cli.",
                found.display()
            ));
        }
        Ok(found)
    }

    /// Starts a simulation session from a sketch (compiled on demand) or a
    /// prebuilt firmware image.
    pub fn start(&mut self, req: StartRequest) -> Result<Value, SimError> {
        let (board, fqbn) = self.resolve_board_input(req.fqbn.as_deref())?;

        if req
            .name
            .as_deref()
            .map(|n| n.trim().is_empty())
            .unwrap_or(false)
        {
            return Err(SimError::new(
                "`name` must not be empty; omit it to auto-name the session",
            ));
        }

        let (sketch_dir, firmware_path, compile) = if let Some(firmware) = req
            .firmware
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let firmware_path = self
                .resolve_firmware_path(firmware)
                .map_err(SimError::new)?;
            let sketch_dir = match req
                .sketch
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                Some(s) => self.resolve_sketch_path(s).ok(),
                None => None,
            };
            (sketch_dir, firmware_path, None)
        } else {
            let sketch_input = match req
                .sketch
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                Some(s) => s.to_owned(),
                None => {
                    let last = self.settings.last_sketch.trim();
                    if last.is_empty() {
                        return Err(SimError::new(
                            "No sketch given. Pass `sketch` (a sketch folder or .ino path), or `firmware` (a prebuilt .hex/.bin), or open a sketch in Arduino Ride first.",
                        ));
                    }
                    last.to_owned()
                }
            };
            let sketch_dir = self
                .resolve_sketch_path(&sketch_input)
                .map_err(SimError::new)?;
            let summary =
                self.compile_sketch(&sketch_input, Some(&fqbn), BTreeMap::new(), false, None)?;
            if !summary.success {
                let detail = summary
                    .diagnostics
                    .iter()
                    .filter(|d| d.severity == "error")
                    .take(4)
                    .map(|d| {
                        let loc = match (&d.file, d.line) {
                            (Some(f), Some(l)) => format!(
                                "{}:{}: ",
                                Path::new(f)
                                    .file_name()
                                    .map(|n| n.to_string_lossy().into_owned())
                                    .unwrap_or_else(|| f.clone()),
                                l
                            ),
                            (_, Some(l)) => format!("line {l}: "),
                            _ => String::new(),
                        };
                        format!("{loc}{}", d.message)
                    })
                    .collect::<Vec<_>>()
                    .join("; ");
                let message = if detail.is_empty() {
                    "Compilation failed; simulation was not started.".to_owned()
                } else {
                    format!("Compilation failed; simulation was not started: {detail}")
                };
                return Err(SimError::with_data(
                    message,
                    json!({"compile": summary, "hint": "Fix the sketch errors and call sim_start again; use arduino_compile to iterate on compile errors without creating a session."}),
                ));
            }
            let firmware_path = summary
                .firmware_hex
                .as_ref()
                .map(PathBuf::from)
                .ok_or_else(|| {
                    SimError::with_data(
                        "Compilation succeeded but no .hex firmware was found in the build folder."
                            .to_owned(),
                        json!({"compile": summary}),
                    )
                })?;
            (Some(sketch_dir), firmware_path, Some(summary))
        };

        // Session id.
        let id = if let Some(name) = req.name.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            if self.sessions.contains_key(name) {
                return Err(SimError::new(format!(
                    "Session `{name}` already exists. Stop it first (sim_stop) or choose another name."
                )));
            }
            name.to_owned()
        } else {
            loop {
                let candidate = format!("sim{}", self.next_id);
                self.next_id += 1;
                if !self.sessions.contains_key(&candidate) {
                    break candidate;
                }
            }
        };

        // Build machine, bus and callbacks.
        let bus = Rc::new(RefCell::new(DisplayBus::default()));
        for display in &req.displays {
            bus.borrow_mut().attach(display).map_err(SimError::new)?;
        }
        let mut machine = Machine::for_device(board.device);
        Session::install_callbacks(&mut machine, &bus);
        let firmware_bytes = fs::read(&firmware_path).map_err(|e| {
            SimError::new(format!(
                "Could not read firmware {}: {e}",
                firmware_path.display()
            ))
        })?;
        machine.load_image(&firmware_bytes, 0).map_err(|e| {
            SimError::with_data(
                format!(
                    "Firmware {} could not be loaded into {} flash: {e}",
                    firmware_path.display(),
                    board.device.name
                ),
                json!({"firmware": absolute_display_path(&firmware_path), "mcu": board.device.name}),
            )
        })?;
        machine.boot();

        let created_at_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        let session = Session {
            id: id.clone(),
            board,
            fqbn,
            sketch: sketch_dir,
            firmware: firmware_path,
            compile,
            machine,
            bus,
            serial: VecDeque::new(),
            serial_total: 0,
            serial_dropped: 0,
            edge_counts: BTreeMap::new(),
            last_edges: VecDeque::new(),
            inputs_digital: BTreeMap::new(),
            inputs_analog: BTreeMap::new(),
            stop: "booted".to_owned(),
            fault: None,
            runs: 0,
            resets: 0,
            created_at_ms,
        };
        let result = session.start_json();
        self.sessions.insert(id, session);
        Ok(result)
    }

    pub fn resolve_session_id(&self, requested: Option<&str>) -> Result<String, SimError> {
        if let Some(id) = requested.map(str::trim).filter(|s| !s.is_empty()) {
            if self.sessions.contains_key(id) {
                return Ok(id.to_owned());
            }
            let ids: Vec<&str> = self.sessions.keys().map(String::as_str).collect();
            return Err(SimError::with_data(
                format!("Unknown session `{id}`."),
                json!({"active_sessions": ids}),
            ));
        }
        match self.sessions.len() {
            0 => Err(SimError::new(
                "No active simulation session. Call sim_start first.",
            )),
            1 => Ok(self.sessions.keys().next().cloned().unwrap_or_default()),
            _ => Err(SimError::with_data(
                "Multiple simulation sessions are active; pass `session`.".to_owned(),
                json!({"active_sessions": self.sessions.keys().collect::<Vec<_>>()}),
            )),
        }
    }

    pub fn session(&self, requested: Option<&str>) -> Result<&Session, SimError> {
        let id = self.resolve_session_id(requested)?;
        self.sessions
            .get(&id)
            .ok_or_else(|| SimError::new(format!("Unknown session `{id}`.")))
    }

    pub fn session_mut(&mut self, requested: Option<&str>) -> Result<&mut Session, SimError> {
        let id = self.resolve_session_id(requested)?;
        self.sessions
            .get_mut(&id)
            .ok_or_else(|| SimError::new(format!("Unknown session `{id}`.")))
    }

    pub fn stop(&mut self, requested: Option<&str>) -> Result<Value, SimError> {
        let id = self.resolve_session_id(requested)?;
        let session = self
            .sessions
            .remove(&id)
            .ok_or_else(|| SimError::new(format!("Unknown session `{id}`.")))?;
        Ok(json!({
            "stopped": id,
            "elapsed_ms": round_to(session.elapsed_ms(), 3),
            "active_sessions": self.sessions.keys().collect::<Vec<_>>(),
        }))
    }

    pub fn active_sessions_json(&self) -> Vec<Value> {
        self.sessions
            .values()
            .map(|s| {
                json!({
                    "session": s.id,
                    "board": s.board.name,
                    "fqbn": s.fqbn,
                    "elapsed_ms": round_to(s.elapsed_ms(), 3),
                    "stop": s.stop,
                    "sketch": s.sketch.as_ref().map(|p| absolute_display_path(p)),
                    "displays": s.bus.borrow().summaries().len(),
                    "serial_total_bytes": s.serial_total,
                })
            })
            .collect()
    }

    pub fn info(&self) -> Value {
        let (cli_version, cli_version_error) = match &self.cli {
            Some(cli) => match cli.version() {
                Ok(v) => (Some(v), None),
                Err(e) => (None, Some(e.to_string())),
            },
            None => (None, None),
        };
        json!({
            "server": "arduino-ride-mcp",
            "version": env!("CARGO_PKG_VERSION"),
            "transport": "stdio (MCP JSON-RPC 2.0)",
            "arduino_cli": {
                "found": self.cli.is_some(),
                "path": self.cli.as_ref().map(|c| absolute_display_path(c.path())),
                "version": cli_version,
                "version_error": cli_version_error,
                "config": self.cli_config_description,
                "error": self.cli_error,
            },
            "paths": {
                "config_dir": absolute_display_path(&self.config_dir),
                "workspace": self.workspace.as_ref().map(|p| absolute_display_path(p)),
                "sketchbook": absolute_display_path(&self.sketchbook),
                "build_root": absolute_display_path(&self.build_root),
            },
            "settings": {
                "last_sketch": self.settings.last_sketch,
                "last_fqbn": self.settings.last_fqbn,
                "additional_urls": self.settings.additional_urls.len(),
            },
            "simulator": {
                "avr_core": "litz-avr 0.17.0 core (vendored)",
                "supported_boards": board::supported_boards(),
                "displays": [
                    {"type": "ssd1306", "auto_detect": "I2C 0x3C/0x3D", "notes": "128x64 or 128x32 (auto from MUX ratio)"},
                    {"type": "sh1106", "auto_detect": "attach explicitly via displays/sim_attach_display", "notes": "128x64, 132-column controller"},
                    {"type": "hd44780", "auto_detect": "I2C PCF8574 at 0x20-0x27/0x38-0x3F (1-byte writes)", "notes": "16x2 default; attach for 20x4 or custom address"},
                ],
                "inputs": ["digital pins (buttons, switches)", "analog pins (potentiometers, sensors; 10-bit ADC)", "Serial RX text"],
                "outputs": ["GPIO levels and edges", "PWM duty", "Serial TX", "OLED framebuffer PNG", "LCD text + PNG"],
                "not_simulated": ["Wi-Fi/Bluetooth/ESP32", "hardware debugger", "SPI TFT/NeoPixel peripherals", "real-time wall-clock"],
            },
            "active_sessions": self.active_sessions_json(),
        })
    }
}

fn extra_locate_cli() -> Option<PathBuf> {
    let exe = cli::exe_name();
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(current) = std::env::current_exe() {
        let mut dir = current.parent().map(Path::to_path_buf);
        for _ in 0..4 {
            let Some(d) = dir else { break };
            candidates.push(d.join(exe));
            candidates.push(d.join("tools").join("arduino-cli").join(exe));
            candidates.push(d.join("dist").join(exe));
            dir = d.parent().map(Path::to_path_buf);
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join(exe));
        candidates.push(cwd.join("tools").join("arduino-cli").join(exe));
        candidates.push(cwd.join("dist").join(exe));
    }
    candidates.into_iter().find(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn analog_inputs_convert_between_raw_and_volts() {
        let (uv, raw) = analog_from_inputs(Some(512.0), None, None).unwrap();
        assert!((2_502_000..=2_503_000).contains(&uv));
        assert_eq!(raw, 512.0);
        let (uv, raw) = analog_from_inputs(None, Some(2.5), None).unwrap();
        assert_eq!(uv, 2_500_000);
        assert!((raw - 511.5).abs() < 0.01);
        let (uv, raw) = analog_from_inputs(None, None, Some(5_000_000.0)).unwrap();
        assert_eq!(uv, 5_000_000);
        assert_eq!(raw, 1023.0);
        assert!(analog_from_inputs(Some(1024.0), None, None).is_err());
        assert!(analog_from_inputs(None, Some(-1.0), None).is_err());
        assert!(analog_from_inputs(None, None, None).is_err());
    }

    #[test]
    fn tail_chars_respects_char_boundaries() {
        assert_eq!(tail_chars("abcdef", 3), "def");
        assert_eq!(tail_chars("abc", 10), "abc");
        assert_eq!(tail_chars("éàüñ", 2), "üñ");
    }
}
