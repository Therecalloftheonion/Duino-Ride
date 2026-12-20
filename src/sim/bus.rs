//! Virtual I2C/SPI peripheral bus attached to a simulated MCU session.
//!
//! The bus auto-detects the display controllers people actually wire to an
//! Arduino: SSD1306 OLEDs at 0x3C/0x3D and HD44780 LCDs behind a PCF8574
//! backpack at 0x20-0x27 / 0x38-0x3F.

use super::display::{DisplayCapture, Hd44780, Oled, OledController};
use serde_json::{json, Value};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default)]
pub struct DisplayRequest {
    pub kind: Option<String>,
    pub address: Option<Value>,
    pub width: Option<usize>,
    pub height: Option<usize>,
    pub cols: Option<usize>,
    pub rows: Option<usize>,
}

impl DisplayRequest {
    pub fn from_json(value: &Value) -> Result<Self, String> {
        let obj = value
            .as_object()
            .ok_or_else(|| "each display must be a JSON object".to_owned())?;
        let kind = obj
            .get("type")
            .or_else(|| obj.get("kind"))
            .and_then(Value::as_str)
            .map(str::to_owned);
        let as_usize = |key: &str| -> Result<Option<usize>, String> {
            match obj.get(key) {
                None | Some(Value::Null) => Ok(None),
                Some(v) => v
                    .as_u64()
                    .map(|n| Some(n as usize))
                    .ok_or_else(|| format!("display field `{key}` must be a non-negative integer")),
            }
        };
        Ok(Self {
            kind,
            address: obj.get("address").cloned(),
            width: as_usize("width")?,
            height: as_usize("height")?,
            cols: as_usize("cols")?,
            rows: as_usize("rows")?,
        })
    }

    pub fn auto() -> Self {
        Self::default()
    }
}

enum I2cDevice {
    Oled(Oled),
    Lcd(Hd44780),
}

impl I2cDevice {
    fn address(&self) -> u8 {
        match self {
            I2cDevice::Oled(d) => d.address,
            I2cDevice::Lcd(d) => d.address,
        }
    }

    fn feed(&mut self, bytes: &[u8]) {
        match self {
            I2cDevice::Oled(d) => d.feed(bytes),
            I2cDevice::Lcd(d) => d.feed(bytes),
        }
    }

    fn summary(&self, index: usize) -> Value {
        match self {
            I2cDevice::Oled(d) => d.summary(index),
            I2cDevice::Lcd(d) => d.summary(index),
        }
    }

    fn capture(&self, index: usize, scale: Option<u32>) -> Result<DisplayCapture, String> {
        match self {
            I2cDevice::Oled(d) => d.capture(index, scale.unwrap_or(4)),
            I2cDevice::Lcd(d) => d.capture(index, scale.unwrap_or(8)),
        }
    }
}

pub struct DisplayBus {
    devices: Vec<I2cDevice>,
    /// Last driven level of each host GPIO pin (updated synchronously by the
    /// MCU's GPIO callback). Kept for peripheral models that need side-band
    /// pins such as a display's D/C or CS line.
    pub pin_levels: [bool; 128],
    pub i2c_transactions: u64,
    pub unknown_i2c: BTreeMap<u8, u64>,
}

impl Default for DisplayBus {
    fn default() -> Self {
        Self {
            devices: Vec::new(),
            pin_levels: [false; 128],
            i2c_transactions: 0,
            unknown_i2c: BTreeMap::new(),
        }
    }
}

pub fn parse_address(value: &Value, default: u8) -> Result<u8, String> {
    let addr = match value {
        Value::Null => default,
        Value::Number(n) => n
            .as_u64()
            .filter(|v| *v <= 0x7F)
            .ok_or_else(|| "I2C address must be a 7-bit number (0x08-0x77)".to_owned())?
            as u8,
        Value::String(s) => {
            let t = s.trim();
            if t.is_empty() {
                default
            } else if let Some(hex) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
                u8::from_str_radix(hex, 16).map_err(|_| format!("invalid hex I2C address `{s}`"))?
            } else {
                t.parse::<u8>().map_err(|_| {
                    format!("invalid I2C address `{s}` (use 0x3C style or a number)")
                })?
            }
        }
        _ => return Err("I2C address must be a number or a string like \"0x3C\"".to_owned()),
    };
    if !(0x08..=0x77).contains(&addr) {
        return Err(format!(
            "I2C address 0x{addr:02X} is outside the 7-bit range 0x08-0x77"
        ));
    }
    Ok(addr)
}

fn is_pcf8574_address(addr: u8) -> bool {
    (0x20..=0x27).contains(&addr) || (0x38..=0x3F).contains(&addr)
}

impl DisplayBus {
    pub fn set_pin(&mut self, host_pin: u8, high: bool) {
        if let Some(slot) = self.pin_levels.get_mut(usize::from(host_pin)) {
            *slot = high;
        }
    }

    /// Called by the MCU's I2C master-write callback once per transaction.
    pub fn i2c_write(&mut self, addr: u8, bytes: &[u8]) {
        self.i2c_transactions += 1;
        if bytes.is_empty() {
            return;
        }
        if let Some(index) = self.devices.iter().position(|d| d.address() == addr) {
            self.devices[index].feed(bytes);
            return;
        }
        // Auto-detect display controllers on their well-known addresses.
        if addr == 0x3C || addr == 0x3D {
            let mut oled = Oled::ssd1306(addr);
            oled.feed(bytes);
            self.devices.push(I2cDevice::Oled(oled));
        } else if is_pcf8574_address(addr) && bytes.len() == 1 {
            let mut lcd = Hd44780::lcd16x2(addr);
            lcd.feed(bytes);
            self.devices.push(I2cDevice::Lcd(lcd));
        } else {
            *self.unknown_i2c.entry(addr).or_insert(0) += 1;
        }
    }

    /// Called by the MCU's I2C master-read callback. None of the modelled
    /// displays return data, so the bus floats high.
    pub fn i2c_read(&mut self, _addr: u8, _len: usize) -> u8 {
        0xFF
    }

    /// Explicitly attaches (or replaces) a display on the bus.
    pub fn attach(&mut self, request: &DisplayRequest) -> Result<Value, String> {
        let kind = request
            .kind
            .as_deref()
            .map(|k| k.trim().to_ascii_lowercase())
            .filter(|k| !k.is_empty())
            .unwrap_or_else(|| {
                if request.cols.is_some() || request.rows.is_some() {
                    "hd44780".to_owned()
                } else if request.width.is_some() || request.height.is_some() {
                    "ssd1306".to_owned()
                } else {
                    "auto".to_owned()
                }
            });
        let address_value = request.address.clone().unwrap_or(Value::Null);
        let device = match kind.as_str() {
            "auto" => {
                return Ok(json!({
                    "attached": false,
                    "message": "Auto-detection is active: SSD1306 OLEDs at 0x3C/0x3D and HD44780+PCF8574 LCDs at 0x20-0x27/0x38-0x3F are detected on the first I2C write.",
                }));
            }
            "ssd1306" | "oled" | "ssd1306_i2c" => {
                let addr = parse_address(&address_value, 0x3C)?;
                let width = request.width.unwrap_or(128);
                let height = request.height.unwrap_or(64);
                I2cDevice::Oled(Oled::new(OledController::Ssd1306, addr, width, height)?)
            }
            "sh1106" | "sh1106_i2c" => {
                let addr = parse_address(&address_value, 0x3C)?;
                let width = request.width.unwrap_or(128);
                let height = request.height.unwrap_or(64);
                I2cDevice::Oled(Oled::new(OledController::Sh1106, addr, width, height)?)
            }
            "hd44780" | "lcd" | "pcf8574" | "lcd1602" | "lcd2004" => {
                let (default_cols, default_rows) =
                    if kind == "lcd2004" { (20, 4) } else { (16, 2) };
                let addr = parse_address(&address_value, 0x27)?;
                let cols = request.cols.unwrap_or(default_cols);
                let rows = request.rows.unwrap_or(default_rows);
                I2cDevice::Lcd(Hd44780::new(addr, cols, rows)?)
            }
            other => {
                return Err(format!(
                    "Unsupported display type `{other}`. Supported: ssd1306, sh1106, hd44780 (PCF8574 LCD), auto."
                ));
            }
        };
        let address = device.address();
        if let Some(existing) = self.devices.iter_mut().find(|d| d.address() == address) {
            *existing = device;
        } else {
            self.devices.push(device);
        }
        let index = self
            .devices
            .iter()
            .position(|d| d.address() == address)
            .unwrap_or(0);
        Ok(self.devices[index].summary(index))
    }

    pub fn summaries(&self) -> Vec<Value> {
        self.devices
            .iter()
            .enumerate()
            .map(|(index, d)| d.summary(index))
            .collect()
    }

    /// Captures full PNG renderings of all (or one selected) display.
    ///
    /// `which` may be a 0-based display index, an I2C address ("0x3C"), or a
    /// type name ("ssd1306", "lcd").
    pub fn captures(
        &self,
        which: Option<&Value>,
        scale: Option<u32>,
    ) -> Result<Vec<DisplayCapture>, String> {
        if self.devices.is_empty() {
            return Err(
                "No display has been detected in this session yet. Run the sketch with sim_run until it initializes the display, or call sim_attach_display for an SH1106 / 20x4 LCD before running."
                    .to_owned(),
            );
        }
        let selected: Vec<usize> = match which {
            None | Some(Value::Null) => (0..self.devices.len()).collect(),
            Some(Value::Number(n)) => {
                let idx = n
                    .as_u64()
                    .ok_or_else(|| "display selector must be a non-negative integer".to_owned())?
                    as usize;
                if idx >= self.devices.len() {
                    return Err(format!(
                        "Display index {idx} does not exist ({} display(s): {}).",
                        self.devices.len(),
                        self.describe_available()
                    ));
                }
                vec![idx]
            }
            Some(Value::String(s)) => {
                let t = s.trim();
                let lower = t.to_ascii_lowercase();
                let by_address = if let Some(hex) = lower.strip_prefix("0x") {
                    u8::from_str_radix(hex, 16).ok()
                } else {
                    t.parse::<u8>()
                        .ok()
                        .filter(|_| t.chars().all(|c| c.is_ascii_digit()))
                };
                if let Some(addr) = by_address {
                    let v: Vec<usize> = self
                        .devices
                        .iter()
                        .enumerate()
                        .filter(|(_, d)| d.address() == addr)
                        .map(|(i, _)| i)
                        .collect();
                    if !v.is_empty() {
                        v
                    } else if let Ok(idx) = t.parse::<usize>() {
                        if idx < self.devices.len() {
                            vec![idx]
                        } else {
                            return Err(format!(
                                "No display matches `{s}` ({}).",
                                self.describe_available()
                            ));
                        }
                    } else {
                        return Err(format!(
                            "No display at address `{s}` ({}).",
                            self.describe_available()
                        ));
                    }
                } else {
                    let v: Vec<usize> = self
                        .devices
                        .iter()
                        .enumerate()
                        .filter(|(_, d)| match d {
                            I2cDevice::Oled(o) => {
                                lower == "oled"
                                    || lower
                                        == match o.controller {
                                            OledController::Ssd1306 => "ssd1306",
                                            OledController::Sh1106 => "sh1106",
                                        }
                            }
                            I2cDevice::Lcd(_) => {
                                lower == "lcd" || lower == "hd44780" || lower == "pcf8574"
                            }
                        })
                        .map(|(i, _)| i)
                        .collect();
                    if v.is_empty() {
                        return Err(format!(
                            "No display matches `{s}` ({}).",
                            self.describe_available()
                        ));
                    }
                    v
                }
            }
            Some(_) => {
                return Err(
                    "display selector must be an index, address string or type name".to_owned(),
                )
            }
        };
        let mut out = Vec::with_capacity(selected.len());
        for index in selected {
            out.push(self.devices[index].capture(index, scale)?);
        }
        Ok(out)
    }

    fn describe_available(&self) -> String {
        self.devices
            .iter()
            .enumerate()
            .map(|(i, d)| {
                let s = d.summary(i);
                format!(
                    "#{} {} at {}",
                    i,
                    s.get("type").and_then(Value::as_str).unwrap_or("display"),
                    s.get("address").and_then(Value::as_str).unwrap_or("?")
                )
            })
            .collect::<Vec<_>>()
            .join(", ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_detects_ssd1306_from_first_write() {
        let mut bus = DisplayBus::default();
        bus.i2c_write(0x3C, &[0x00, 0xAE, 0x8D, 0x14]);
        let summaries = bus.summaries();
        assert_eq!(summaries.len(), 1);
        assert_eq!(summaries[0]["type"], "ssd1306");
        assert_eq!(summaries[0]["address"], "0x3C");
        assert_eq!(summaries[0]["display_on"], false);
    }

    #[test]
    fn auto_detects_lcd_on_single_byte_pcf8574_writes() {
        let mut bus = DisplayBus::default();
        bus.i2c_write(0x27, &[0x00]);
        bus.i2c_write(0x27, &[0x30]);
        assert_eq!(bus.summaries().len(), 1);
        assert_eq!(bus.summaries()[0]["type"], "hd44780");
        assert_eq!(bus.summaries()[0]["address"], "0x27");
    }

    #[test]
    fn explicit_attach_supports_sh1106_and_20x4_lcd() {
        let mut bus = DisplayBus::default();
        let info = bus
            .attach(&DisplayRequest {
                kind: Some("sh1106".into()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(info["type"], "sh1106");
        assert_eq!(info["height"], 64);
        let info = bus
            .attach(&DisplayRequest {
                kind: Some("lcd2004".into()),
                address: Some(json!("0x3f")),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(info["cols"], 20);
        assert_eq!(info["rows"], 4);
        assert_eq!(info["address"], "0x3F");
    }

    #[test]
    fn captures_reports_clear_error_without_display_and_filters_by_address() {
        let mut bus = DisplayBus::default();
        assert!(bus.captures(None, None).is_err());
        bus.i2c_write(0x3C, &[0x00, 0xAF, 0x21, 0x00, 0x7F, 0x22, 0x00, 0x07]);
        bus.i2c_write(0x3C, &[0x40, 0xFF]);
        let captures = bus.captures(Some(&json!("0x3C")), Some(2)).unwrap();
        assert_eq!(captures.len(), 1);
        assert_eq!(captures[0].info["width"], 128);
        assert_eq!(captures[0].info["pixels_lit"], 8);
        assert!(bus.captures(Some(&json!("0x3D")), None).is_err());
    }

    #[test]
    fn display_request_defaults_infer_kind_from_dimensions() {
        let lcd = DisplayRequest::from_json(&json!({"cols": 16, "rows": 2})).unwrap();
        assert_eq!(lcd.cols, Some(16));
        let mut bus = DisplayBus::default();
        let info = bus.attach(&lcd).unwrap();
        assert_eq!(info["type"], "hd44780");
        assert_eq!(info["cols"], 16);
        let oled = DisplayRequest::from_json(&json!({"height": 32})).unwrap();
        let info = bus.attach(&oled).unwrap();
        assert_eq!(info["type"], "ssd1306");
        assert_eq!(info["height"], 32);
    }
}
