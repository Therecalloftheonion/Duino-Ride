//! Supported AVR boards, Arduino-pin to emulator-host-pin mapping and analog
//! channel tables.
//!
//! The vendored Litz core numbers ATmega328P pins using the Arduino Uno header
//! (D0..D19) and the other parts using `port position * 8 + bit`. This module
//! translates Arduino digital/analog pin numbers into that host numbering for
//! the boards Arduino Ride can simulate.

use litz_avr::{Device, PinNumbering, ATMEGA2560, ATMEGA328P, ATMEGA32U4, ATTINY85};
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChipFamily {
    Mega328,
    Mega2560,
    Mega32U4,
    Attiny85,
}

pub struct BoardSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub device: &'static Device,
    pub family: ChipFamily,
    /// Highest Arduino digital pin number (including analog aliases).
    pub max_pin: u8,
    pub led_pin: u8,
    pub pwm_pins: &'static [u8],
    /// Arduino pin number of A0.
    pub analog_base: u8,
    pub analog_count: u8,
}

const UNO_PWM: &[u8] = &[3, 5, 6, 9, 10, 11];
const MEGA_PWM: &[u8] = &[2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 44, 45, 46];
const LEONARDO_PWM: &[u8] = &[3, 5, 6, 9, 10, 11, 13];

static BOARD_UNO: BoardSpec = BoardSpec {
    id: "uno",
    name: "Arduino Uno",
    device: &ATMEGA328P,
    family: ChipFamily::Mega328,
    max_pin: 19,
    led_pin: 13,
    pwm_pins: UNO_PWM,
    analog_base: 14,
    analog_count: 6,
};

static BOARD_NANO: BoardSpec = BoardSpec {
    id: "nano",
    name: "Arduino Nano",
    device: &ATMEGA328P,
    family: ChipFamily::Mega328,
    max_pin: 21,
    led_pin: 13,
    pwm_pins: UNO_PWM,
    analog_base: 14,
    analog_count: 8,
};

static BOARD_PRO: BoardSpec = BoardSpec {
    id: "pro",
    name: "Arduino Pro Mini",
    device: &ATMEGA328P,
    family: ChipFamily::Mega328,
    max_pin: 21,
    led_pin: 13,
    pwm_pins: UNO_PWM,
    analog_base: 14,
    analog_count: 8,
};

static BOARD_MEGA: BoardSpec = BoardSpec {
    id: "mega",
    name: "Arduino Mega 2560",
    device: &ATMEGA2560,
    family: ChipFamily::Mega2560,
    max_pin: 69,
    led_pin: 13,
    pwm_pins: MEGA_PWM,
    analog_base: 54,
    analog_count: 16,
};

static BOARD_LEONARDO: BoardSpec = BoardSpec {
    id: "leonardo",
    name: "Arduino Leonardo",
    device: &ATMEGA32U4,
    family: ChipFamily::Mega32U4,
    max_pin: 30,
    led_pin: 13,
    pwm_pins: LEONARDO_PWM,
    analog_base: 18,
    analog_count: 12,
};

static BOARD_MICRO: BoardSpec = BoardSpec {
    id: "micro",
    name: "Arduino Micro",
    device: &ATMEGA32U4,
    family: ChipFamily::Mega32U4,
    max_pin: 30,
    led_pin: 13,
    pwm_pins: LEONARDO_PWM,
    analog_base: 18,
    analog_count: 12,
};

static BOARD_ATTINY85: BoardSpec = BoardSpec {
    id: "attiny85",
    name: "ATtiny85",
    device: &ATTINY85,
    family: ChipFamily::Attiny85,
    max_pin: 5,
    led_pin: 1,
    pwm_pins: &[0, 1],
    analog_base: 0,
    analog_count: 0,
};

/// Arduino Mega 2560 digital pin -> (port letter, bit), from the Arduino AVR
/// core's `variants/mega/pins_arduino.h` (pins 0..69, A0 = 54).
const MEGA_PIN_MAP: &[(char, u8)] = &[
    ('E', 0),
    ('E', 1),
    ('E', 4),
    ('E', 5),
    ('G', 5),
    ('E', 3),
    ('H', 3),
    ('H', 4),
    ('H', 5),
    ('H', 6),
    ('B', 4),
    ('B', 5),
    ('B', 6),
    ('B', 7),
    ('J', 1),
    ('J', 0),
    ('H', 1),
    ('H', 0),
    ('D', 3),
    ('D', 2),
    ('D', 1),
    ('D', 0),
    ('A', 0),
    ('A', 1),
    ('A', 2),
    ('A', 3),
    ('A', 4),
    ('A', 5),
    ('A', 6),
    ('A', 7),
    ('C', 7),
    ('C', 6),
    ('C', 5),
    ('C', 4),
    ('C', 3),
    ('C', 2),
    ('C', 1),
    ('C', 0),
    ('D', 7),
    ('G', 2),
    ('G', 1),
    ('G', 0),
    ('L', 7),
    ('L', 6),
    ('L', 5),
    ('L', 4),
    ('L', 3),
    ('L', 2),
    ('L', 1),
    ('L', 0),
    ('B', 3),
    ('B', 2),
    ('B', 1),
    ('B', 0),
    ('F', 0),
    ('F', 1),
    ('F', 2),
    ('F', 3),
    ('F', 4),
    ('F', 5),
    ('F', 6),
    ('F', 7),
    ('K', 0),
    ('K', 1),
    ('K', 2),
    ('K', 3),
    ('K', 4),
    ('K', 5),
    ('K', 6),
    ('K', 7),
];

/// Arduino Leonardo / Micro digital pin -> (port letter, bit), from the
/// Arduino AVR core's `variants/leonardo/pins_arduino.h` (pins 0..30).
const LEONARDO_PIN_MAP: &[(char, u8)] = &[
    ('D', 2),
    ('D', 3),
    ('D', 1),
    ('D', 0),
    ('D', 4),
    ('C', 6),
    ('D', 7),
    ('E', 6),
    ('B', 4),
    ('B', 5),
    ('B', 6),
    ('B', 7),
    ('D', 6),
    ('C', 7),
    ('B', 3),
    ('B', 1),
    ('B', 2),
    ('B', 0),
    ('F', 7),
    ('F', 6),
    ('F', 5),
    ('F', 4),
    ('F', 1),
    ('F', 0),
    ('D', 4),
    ('D', 7),
    ('B', 4),
    ('B', 5),
    ('B', 6),
    ('D', 6),
    ('D', 5),
];

/// ATtiny85 A0..A5 -> ADC channels (ATtiny85 datasheet: PB5=ADC0, PB2=ADC1,
/// PB4=ADC2, PB3=ADC3, PB0? PB1? — only ADC0..3 are bonded on the 8-pin part).
const LEONARDO_ANALOG_CHANNELS: &[u8] = &[7, 6, 5, 4, 1, 0, 8, 10, 11, 12, 13, 9];

fn host_for_port_bit(device: &Device, letter: char, bit: u8) -> Option<u8> {
    if device.numbering == PinNumbering::ArduinoUno {
        return None;
    }
    for port in device.ports {
        if port.letter.as_bytes().first().copied() == Some(letter as u8)
            && port.mask & (1 << bit) != 0
        {
            return Some(port.number * 8 + bit);
        }
    }
    None
}

/// Expands convenience aliases (`uno`, `nano`, `mega`, ...) into full FQBNs and
/// leaves anything else untouched.
pub fn expand_fqbn(input: &str) -> Result<String, String> {
    let text = input.trim();
    if text.is_empty() {
        return Err("fqbn must not be empty (for example \"arduino:avr:uno\")".to_owned());
    }
    let alias = match text.to_ascii_lowercase().as_str() {
        "uno" => "arduino:avr:uno",
        "nano" => "arduino:avr:nano",
        "mega" | "mega2560" => "arduino:avr:mega",
        "leonardo" => "arduino:avr:leonardo",
        "micro" => "arduino:avr:micro",
        "pro" | "promini" | "pro-mini" | "pro_mini" => "arduino:avr:pro",
        "min" => "arduino:avr:min",
        _ => return Ok(text.to_owned()),
    };
    Ok(alias.to_owned())
}

/// Resolves an FQBN or alias to a board the simulator can execute.
pub fn resolve_board(fqbn: &str) -> Result<&'static BoardSpec, String> {
    let expanded = expand_fqbn(fqbn)?;
    let lower = expanded.to_ascii_lowercase();
    if let Some(rest) = lower.strip_prefix("arduino:avr:") {
        let id = rest.split(':').next().unwrap_or("");
        if id == "mega" && lower.contains("atmega1280") {
            return Err(
                "The ATmega1280 variant is not emulated; select the ATmega2560 CPU (arduino:avr:mega:cpu=atmega2560)."
                    .to_owned(),
            );
        }
        let board = match id {
            "uno" | "duemilanove" | "diecimila" | "ng" | "fio" | "bt" | "lilypad" | "ethernet" => {
                &BOARD_UNO
            }
            "nano" => &BOARD_NANO,
            "pro" | "min" => &BOARD_PRO,
            "mega" | "mega2560" | "megaadk" => &BOARD_MEGA,
            "leonardo" | "yun" | "circuitplay32u4" => &BOARD_LEONARDO,
            "micro" => &BOARD_MICRO,
            _ => {
                return Err(format!(
                    "Board `{fqbn}` is not supported. The simulator knows: arduino:avr:uno, nano, pro/min, mega (ATmega2560), leonardo, micro (ATmega32U4)."
                ));
            }
        };
        return Ok(board);
    }
    if lower.contains("attiny85") {
        return Ok(&BOARD_ATTINY85);
    }
    if lower.contains("mega2560") || lower.ends_with(":mega") {
        return Ok(&BOARD_MEGA);
    }
    if lower.contains("atmega32u4") || lower.contains("leonardo") || lower.contains(":micro") {
        return Ok(&BOARD_LEONARDO);
    }
    if lower.contains("nano") {
        return Ok(&BOARD_NANO);
    }
    if lower.contains("uno") {
        return Ok(&BOARD_UNO);
    }
    if lower.contains("atmega328") || lower.contains("promini") || lower.contains("pro-mini") {
        return Ok(&BOARD_UNO);
    }
    Err(format!(
        "Board `{fqbn}` is not supported by the AVR simulator. Supported: arduino:avr:uno, nano, pro, mega (ATmega2560), leonardo, micro (ATmega32U4) and ATtiny85. Other architectures (ESP32, SAMD, RP2040, STM32, ...) cannot be simulated."
    ))
}

/// Returns the list of supported boards for tool descriptions and info output.
pub fn supported_boards() -> Vec<serde_json::Value> {
    [
        (&BOARD_UNO, "arduino:avr:uno"),
        (&BOARD_NANO, "arduino:avr:nano"),
        (&BOARD_PRO, "arduino:avr:pro"),
        (&BOARD_MEGA, "arduino:avr:mega"),
        (&BOARD_LEONARDO, "arduino:avr:leonardo"),
        (&BOARD_MICRO, "arduino:avr:micro"),
    ]
    .into_iter()
    .map(|(b, fqbn)| {
        serde_json::json!({
            "fqbn": fqbn,
            "name": b.name,
            "mcu": b.device.name,
            "analog_pins": format!("A0-A{}", b.analog_count.saturating_sub(1)),
            "digital_pins": b.max_pin,
        })
    })
    .collect()
}

impl BoardSpec {
    pub fn host_pin(&self, arduino_pin: u8) -> Option<u8> {
        if arduino_pin > self.max_pin {
            return None;
        }
        match self.family {
            ChipFamily::Mega328 => {
                if arduino_pin <= 19 {
                    Some(arduino_pin)
                } else {
                    // A6/A7 on the Nano/Pro Mini are analog-only inputs.
                    None
                }
            }
            ChipFamily::Mega2560 => {
                let &(letter, bit) = MEGA_PIN_MAP.get(usize::from(arduino_pin))?;
                host_for_port_bit(self.device, letter, bit)
            }
            ChipFamily::Mega32U4 => {
                let &(letter, bit) = LEONARDO_PIN_MAP.get(usize::from(arduino_pin))?;
                host_for_port_bit(self.device, letter, bit)
            }
            ChipFamily::Attiny85 => {
                if arduino_pin <= 5 {
                    host_for_port_bit(self.device, 'B', arduino_pin)
                } else {
                    None
                }
            }
        }
    }

    /// Maps an emulator host pin back to an Arduino pin number.
    pub fn arduino_pin(&self, host_pin: u8) -> Option<u8> {
        (0..=self.max_pin).find(|&pin| self.host_pin(pin) == Some(host_pin))
    }

    pub fn analog_channel_for_index(&self, analog_index: u8) -> Option<u8> {
        if analog_index >= self.analog_count {
            return None;
        }
        match self.family {
            ChipFamily::Mega328 | ChipFamily::Mega2560 => Some(analog_index),
            ChipFamily::Mega32U4 => LEONARDO_ANALOG_CHANNELS
                .get(usize::from(analog_index))
                .copied(),
            ChipFamily::Attiny85 => None,
        }
    }

    /// ADC channel for an Arduino pin number in `A0..` range.
    pub fn analog_channel_for_pin(&self, arduino_pin: u8) -> Result<u8, String> {
        if self.analog_count == 0 {
            return Err(format!(
                "{} does not expose analog inputs in the simulator",
                self.name
            ));
        }
        if arduino_pin >= self.analog_base && arduino_pin < self.analog_base + self.analog_count {
            let index = arduino_pin - self.analog_base;
            self.analog_channel_for_index(index)
                .ok_or_else(|| format!("A{index} is not an ADC input on {}", self.name))
        } else if self.family == ChipFamily::Mega32U4 && (24..=29).contains(&arduino_pin) {
            // Leonardo/Micro also expose A6..A11 at D24..D29 (shared GPIO).
            let index = 6 + (arduino_pin - 24);
            self.analog_channel_for_index(index)
                .ok_or_else(|| format!("D{arduino_pin} is not an analog input on {}", self.name))
        } else {
            Err(format!(
                "D{arduino_pin} is not an analog input; use {} (A0-A{}) or an analog-capable pin number (>= {})",
                self.analog_pin_name(0),
                self.analog_count - 1,
                self.analog_base
            ))
        }
    }

    pub fn analog_pin_name(&self, index: u8) -> String {
        format!("A{index}")
    }

    /// Parses `"D2"`, `"2"`, `"A0"`, or any analog alias into an Arduino pin
    /// number (A0 = `analog_base`).
    pub fn parse_pin(&self, text: &str) -> Result<u8, String> {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Err("pin must not be empty".to_owned());
        }
        let upper = trimmed.to_ascii_uppercase();
        if let Some(rest) = upper.strip_prefix('A') {
            if let Ok(index) = rest.parse::<u8>() {
                if index >= self.analog_count {
                    return Err(format!(
                        "{} has no analog pin A{index} (valid: A0-A{})",
                        self.name,
                        self.analog_count.saturating_sub(1)
                    ));
                }
                return Ok(self.analog_base + index);
            }
            return Err(format!(
                "invalid analog pin `{text}` (expected A0, A1, ...)"
            ));
        }
        let digit_part = upper.strip_prefix('D').unwrap_or(&upper);
        let number = digit_part
            .parse::<u8>()
            .map_err(|_| format!("invalid pin `{text}` (expected 2, \"D2\" or \"A0\")"))?;
        if number > self.max_pin {
            return Err(format!(
                "pin {number} is out of range for {} (valid digital pins: 0-{})",
                self.name, self.max_pin
            ));
        }
        Ok(number)
    }

    pub fn parse_pin_value(&self, value: &Value) -> Result<u8, String> {
        match value {
            Value::Number(n) => {
                let v = n
                    .as_u64()
                    .filter(|v| *v <= u64::from(u8::MAX))
                    .ok_or_else(|| "pin number must be between 0 and 255".to_owned())?
                    as u8;
                if v > self.max_pin {
                    return Err(format!(
                        "pin {v} is out of range for {} (valid digital pins: 0-{})",
                        self.name, self.max_pin
                    ));
                }
                Ok(v)
            }
            Value::String(s) => self.parse_pin(s),
            _ => Err("pin must be a number or a string such as \"D2\" or \"A0\"".to_owned()),
        }
    }

    /// Parses an analog source spec: `"A0"` style names, or an Arduino pin
    /// number in the analog range (e.g. 14 on Uno).
    pub fn parse_analog_pin(&self, value: &Value) -> Result<(u8, u8), String> {
        match value {
            Value::String(s) => {
                let t = s.trim();
                let upper = t.to_ascii_uppercase();
                if let Some(rest) = upper.strip_prefix('A') {
                    let index = rest
                        .parse::<u8>()
                        .map_err(|_| format!("invalid analog pin `{s}` (expected A0, A1, ...)"))?;
                    if index >= self.analog_count {
                        return Err(format!(
                            "{} has no analog pin A{index} (valid: A0-A{})",
                            self.name,
                            self.analog_count.saturating_sub(1)
                        ));
                    }
                    let channel = self
                        .analog_channel_for_index(index)
                        .ok_or_else(|| format!("A{index} has no ADC channel on {}", self.name))?;
                    return Ok((self.analog_base + index, channel));
                }
                let pin = self.parse_pin(t)?;
                let channel = self.analog_channel_for_pin(pin)?;
                Ok((pin, channel))
            }
            Value::Number(n) => {
                let pin = n
                    .as_u64()
                    .filter(|v| *v <= u64::from(u8::MAX))
                    .ok_or_else(|| "analog pin number must be between 0 and 255".to_owned())?
                    as u8;
                let channel = self.analog_channel_for_pin(pin)?;
                Ok((pin, channel))
            }
            _ => Err(
                "analog pin must be a string like \"A0\" or an Arduino pin number such as 14"
                    .to_owned(),
            ),
        }
    }

    pub fn pin_label(&self, arduino_pin: u8) -> String {
        if self.analog_count > 0
            && arduino_pin >= self.analog_base
            && arduino_pin < self.analog_base + self.analog_count
        {
            format!("A{} (D{})", arduino_pin - self.analog_base, arduino_pin)
        } else {
            format!("D{arduino_pin}")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn aliases_expand_and_unsupported_boards_are_rejected() {
        assert_eq!(expand_fqbn("uno").unwrap(), "arduino:avr:uno");
        assert_eq!(expand_fqbn(" mega2560 ").unwrap(), "arduino:avr:mega");
        assert_eq!(resolve_board("nano").unwrap().id, "nano");
        assert_eq!(
            resolve_board("arduino:avr:leonardo").unwrap().device.name,
            "atmega32u4"
        );
        assert_eq!(
            resolve_board("arduino:avr:mega:cpu=atmega2560").unwrap().id,
            "mega"
        );
        assert!(resolve_board("esp32:esp32:esp32").is_err());
        assert!(resolve_board("arduino:avr:mega:cpu=atmega1280").is_err());
        assert_eq!(
            resolve_board("ATTinyCore:avr:attiny85").unwrap().id,
            "attiny85"
        );
    }

    #[test]
    fn uno_pin_and_analog_mapping() {
        let b = resolve_board("uno").unwrap();
        assert_eq!(b.parse_pin("D13").unwrap(), 13);
        assert_eq!(b.parse_pin("2").unwrap(), 2);
        assert_eq!(b.parse_pin("A0").unwrap(), 14);
        assert_eq!(b.parse_pin("a5").unwrap(), 19);
        assert!(b.parse_pin("D20").is_err());
        assert!(b.parse_pin("A6").is_err());
        assert_eq!(b.host_pin(13), Some(13));
        assert_eq!(b.host_pin(19), Some(19));
        assert_eq!(b.parse_analog_pin(&json!("A0")).unwrap(), (14, 0));
        assert_eq!(b.parse_analog_pin(&json!("A5")).unwrap(), (19, 5));
        assert_eq!(b.parse_analog_pin(&json!(14)).unwrap(), (14, 0));
        assert!(b.parse_analog_pin(&json!("A6")).is_err());
        assert!(b.parse_analog_pin(&json!(13)).is_err());
    }

    #[test]
    fn nano_exposes_a6_and_a7_analog_only() {
        let b = resolve_board("nano").unwrap();
        assert_eq!(b.parse_pin("A7").unwrap(), 21);
        assert_eq!(b.parse_analog_pin(&json!("A7")).unwrap(), (21, 7));
        assert_eq!(b.host_pin(20), None);
        assert_eq!(b.host_pin(21), None);
    }

    #[test]
    fn mega_and_leonardo_pin_tables_round_trip_through_host_numbering() {
        let mega = resolve_board("mega").unwrap();
        for pin in 0..=mega.max_pin {
            let host = mega
                .host_pin(pin)
                .unwrap_or_else(|| panic!("mega pin {pin} should map to a host pin"));
            assert_eq!(
                mega.arduino_pin(host),
                Some(pin),
                "mega pin {pin} -> host {host} should round-trip"
            );
            assert!(
                mega.device.port_of_pin(host).is_some(),
                "mega host pin {host} must exist on the device"
            );
        }
        assert_eq!(mega.parse_pin("A0").unwrap(), 54);
        assert_eq!(mega.parse_analog_pin(&json!("A15")).unwrap(), (69, 15));

        let leo = resolve_board("leonardo").unwrap();
        for pin in 0..=leo.max_pin {
            let host = leo
                .host_pin(pin)
                .unwrap_or_else(|| panic!("leonardo pin {pin} should map"));
            let mapped_back = leo.arduino_pin(host);
            assert_eq!(
                leo.host_pin(mapped_back.expect("host pin should map back to an Arduino pin")),
                Some(host),
                "leonardo pin {pin} -> host {host}"
            );
            assert!(leo.device.port_of_pin(host).is_some());
        }
        // Shared-port aliases resolve to the first Arduino pin on that port bit.
        assert_eq!(leo.host_pin(4), leo.host_pin(24));
        assert_eq!(leo.arduino_pin(leo.host_pin(24).unwrap()), Some(4));
        assert_eq!(leo.parse_pin("A0").unwrap(), 18);
        assert_eq!(leo.parse_analog_pin(&json!("A0")).unwrap(), (18, 7));
        assert_eq!(leo.parse_analog_pin(&json!("A5")).unwrap(), (23, 0));
        assert_eq!(leo.parse_analog_pin(&json!("A11")).unwrap(), (29, 9));
    }
}
