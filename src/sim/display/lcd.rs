//! HD44780 character LCD controller reachable through a PCF8574 I2C backpack
//! (the wiring used by `LiquidCrystal_I2C` and most 16x2 / 20x4 LCD modules).

use super::{encode_png, font5x7};
use serde_json::{json, Value};

const PCF_RS: u8 = 0x01;
const PCF_RW: u8 = 0x02;
const PCF_EN: u8 = 0x04;
const PCF_BACKLIGHT: u8 = 0x08;

pub struct Hd44780 {
    pub address: u8,
    pub cols: usize,
    pub rows: usize,
    /// Display data RAM (DDRAM), 128 bytes, initialised to spaces.
    pub ddram: [u8; 128],
    /// Character generator RAM: 8 user characters of 8 rows x 5 bits.
    pub cgram: [u8; 64],
    addr_counter: u8,
    cgram_mode: bool,
    pub display_on: bool,
    pub cursor_on: bool,
    pub blink_on: bool,
    pub backlight: bool,
    increment: bool,
    entry_shift: bool,
    display_shift: i32,
    /// False until the power-on 8-bit handshake switches the controller to
    /// 4-bit bus mode.
    four_bit: bool,
    high_nibble: Option<u8>,
    last_en: bool,
    latch_rs: bool,
    latch_rw: bool,
    latch_nibble: u8,
    pub transactions: u64,
    pub commands: u64,
    pub data_writes: u64,
}

impl Hd44780 {
    pub fn new(address: u8, cols: usize, rows: usize) -> Result<Self, String> {
        if !(8..=40).contains(&cols) {
            return Err(format!("LCD columns must be between 8 and 40 (got {cols})"));
        }
        if !(1..=4).contains(&rows) {
            return Err(format!("LCD rows must be between 1 and 4 (got {rows})"));
        }
        Ok(Self {
            address,
            cols,
            rows,
            ddram: [b' '; 128],
            cgram: [0; 64],
            addr_counter: 0,
            cgram_mode: false,
            display_on: false,
            cursor_on: false,
            blink_on: false,
            backlight: false,
            increment: true,
            entry_shift: false,
            display_shift: 0,
            four_bit: false,
            high_nibble: None,
            last_en: false,
            latch_rs: false,
            latch_rw: false,
            latch_nibble: 0,
            transactions: 0,
            commands: 0,
            data_writes: 0,
        })
    }

    pub fn lcd16x2(address: u8) -> Self {
        Self::new(address, 16, 2).expect("valid 16x2 geometry")
    }

    /// Feeds one I2C write transaction to the PCF8574 backpack.
    /// Backpack wiring: P7..P4 = D7..D4, P3 = backlight, P2 = EN, P1 = RW, P0 = RS.
    pub fn feed(&mut self, bytes: &[u8]) {
        let Some(&byte) = bytes.first() else {
            return;
        };
        self.transactions += 1;
        let rs = byte & PCF_RS != 0;
        let rw = byte & PCF_RW != 0;
        let en = byte & PCF_EN != 0;
        self.backlight = byte & PCF_BACKLIGHT != 0;
        if en {
            self.latch_rs = rs;
            self.latch_rw = rw;
            self.latch_nibble = (byte >> 4) & 0x0F;
        }
        // Data and RS are stable while EN is high; the controller latches the
        // nibble on the falling edge of EN (which still carries the same
        // data/RS bits from the backpack).
        if self.last_en && !en {
            self.pulse(self.latch_rs, self.latch_rw, self.latch_nibble);
        }
        self.last_en = en;
    }

    fn pulse(&mut self, rs: bool, rw: bool, nibble: u8) {
        if rw {
            // Reads (busy flag / DDRAM) are not driven by the backpack model.
            return;
        }
        if !self.four_bit {
            // Power-on 8-bit interface: 0x3, 0x3, 0x3 then 0x2 latches switch
            // the controller into 4-bit mode.
            match nibble {
                0x03 => {
                    self.commands += 1;
                    return;
                }
                0x02 => {
                    self.commands += 1;
                    self.four_bit = true;
                    self.high_nibble = None;
                    return;
                }
                _ => {
                    // A library that starts straight with paired nibbles.
                    self.four_bit = true;
                    self.high_nibble = Some(nibble);
                    return;
                }
            }
        }
        if let Some(high) = self.high_nibble.take() {
            let byte = (high << 4) | (nibble & 0x0F);
            if rs {
                self.data_writes += 1;
                self.write_data(byte);
            } else {
                self.commands += 1;
                self.execute_command(byte);
            }
        } else {
            self.high_nibble = Some(nibble & 0x0F);
        }
    }

    fn row_base(&self, row: usize) -> u8 {
        match self.rows {
            1 => 0x00,
            2 => {
                if row == 1 {
                    0x40
                } else {
                    0x00
                }
            }
            3 => [0x00, 0x40, 0x14][row.min(2)],
            _ => [0x00, 0x40, 0x14, 0x54][row.min(3)],
        }
    }

    fn next_ddram(&self, addr: u8, increment: bool) -> u8 {
        let a = addr & 0x7F;
        if increment {
            match a {
                0x27 if self.rows != 4 => 0x40,
                0x67 => 0x00,
                0x13 if self.rows == 4 => 0x40,
                0x53 if self.rows == 4 => 0x14,
                0x27 if self.rows == 4 => 0x54,
                _ => (a + 1) & 0x7F,
            }
        } else {
            match a {
                0x40 if self.rows == 4 => 0x13,
                0x40 => 0x27,
                0x00 => 0x67,
                0x14 if self.rows == 4 => 0x53,
                0x54 if self.rows == 4 => 0x27,
                _ => a.wrapping_sub(1) & 0x7F,
            }
        }
    }

    fn write_data(&mut self, byte: u8) {
        let addr = self.addr_counter;
        if self.cgram_mode {
            self.cgram[(addr as usize) & 0x3F] = byte & 0x3F;
            let a = addr & 0x3F;
            self.addr_counter = if self.increment {
                (a + 1) & 0x3F
            } else {
                a.wrapping_sub(1) & 0x3F
            };
            return;
        }
        self.ddram[(addr as usize) & 0x7F] = byte;
        if self.entry_shift {
            // Writing with S=1 shifts the display so the cursor stays put.
            self.display_shift += if self.increment { -1 } else { 1 };
            self.normalize_shift();
        }
        self.addr_counter = self.next_ddram(addr, self.increment);
    }

    fn normalize_shift(&mut self) {
        let cols = self.cols as i32;
        self.display_shift = self.display_shift.rem_euclid(cols);
    }

    fn execute_command(&mut self, byte: u8) {
        match byte {
            0x01 => {
                // Clear display.
                self.ddram.fill(b' ');
                self.addr_counter = 0;
                self.cgram_mode = false;
                self.display_shift = 0;
                self.increment = true;
                self.entry_shift = false;
            }
            0x02 => {
                // Return home.
                self.addr_counter = 0;
                self.cgram_mode = false;
                self.display_shift = 0;
            }
            0x04..=0x07 => {
                self.increment = byte & 0x02 != 0;
                self.entry_shift = byte & 0x01 != 0;
            }
            0x08..=0x0F => {
                self.display_on = byte & 0x04 != 0;
                self.cursor_on = byte & 0x02 != 0;
                self.blink_on = byte & 0x01 != 0;
            }
            0x10..=0x1F => {
                let right = byte & 0x04 != 0;
                if byte & 0x08 != 0 {
                    self.display_shift += if right { 1 } else { -1 };
                    self.normalize_shift();
                } else {
                    let a = self.addr_counter & 0x7F;
                    self.addr_counter = if right {
                        self.next_ddram(a, true)
                    } else {
                        self.next_ddram(a, false)
                    };
                }
            }
            0x20..=0x3F => {
                // Function set (bus width / line count / font) is fixed by the
                // configured geometry; nothing further to update.
            }
            0x40..=0x7F => {
                self.cgram_mode = true;
                self.addr_counter = byte & 0x3F;
            }
            0x80..=0xFF => {
                self.cgram_mode = false;
                self.addr_counter = byte & 0x7F;
            }
            _ => {}
        }
    }

    fn screen_col(&self, ddram_col: usize) -> Option<usize> {
        if ddram_col >= self.cols {
            return None;
        }
        Some(((ddram_col as i32 + self.display_shift).rem_euclid(self.cols as i32)) as usize)
    }

    fn cursor_position(&self) -> Option<(usize, usize)> {
        if self.cgram_mode || self.addr_counter >= 0x68 {
            return None;
        }
        let a = self.addr_counter;
        for row in 0..self.rows {
            let base = self.row_base(row);
            if a >= base && usize::from(a - base) < self.cols {
                let col = self.screen_col(usize::from(a - base))?;
                return Some((row, col));
            }
        }
        None
    }

    /// Text currently visible on the panel, one string per row (trailing
    /// blanks trimmed). Custom CGRAM glyphs are shown as `*`.
    pub fn text_rows(&self) -> Vec<String> {
        let mut rows = Vec::with_capacity(self.rows);
        for row in 0..self.rows {
            let base = self.row_base(row) as usize;
            let mut line = String::new();
            for x in 0..self.cols {
                let src = (x as i32 - self.display_shift).rem_euclid(self.cols as i32) as usize;
                let code = self.ddram[(base + src) & 0x7F];
                line.push(display_char(code));
            }
            rows.push(line.trim_end().to_owned());
        }
        rows
    }

    /// Converts a character code into its 8 pixel rows (bit 0 = left column).
    fn glyph_rows(&self, code: u8) -> [u8; 8] {
        let mut rows = [0u8; 8];
        if code < 8 {
            for (row, out) in rows.iter_mut().enumerate() {
                *out = self.cgram[code as usize * 8 + row] & 0x1F;
            }
            return rows;
        }
        let index = if (0x20..=0x7F).contains(&code) {
            (code - 0x20) as usize
        } else {
            (b'?' - 0x20) as usize
        };
        let columns = font5x7::FONT_5X7[index];
        for (row, out) in rows.iter_mut().enumerate() {
            let mut bits = 0u8;
            for (col, column) in columns.iter().enumerate() {
                if column & (1 << row) != 0 {
                    bits |= 1 << col;
                }
            }
            *out = bits;
        }
        rows
    }

    /// Renders the visible panel to a logical RGB buffer with crisp pixels.
    pub fn render_rgb(&self) -> (usize, usize, Vec<u8>) {
        let margin = 2usize;
        let cell_w = 6usize;
        let cell_h = 9usize;
        let width = self.cols * cell_w + margin * 2;
        let height = self.rows * cell_h + margin * 2;
        let bg = if self.backlight {
            [10u8, 48, 122]
        } else {
            [18, 30, 25]
        };
        let fg = if self.backlight {
            [236u8, 246, 255]
        } else {
            [116, 148, 128]
        };
        let cursor_color = if self.backlight {
            [255u8, 188, 74]
        } else {
            [160, 140, 90]
        };
        let mut rgb = vec![0u8; width * height * 3];
        for y in 0..height {
            for x in 0..width {
                let i = (y * width + x) * 3;
                rgb[i..i + 3].copy_from_slice(&bg);
            }
        }
        let mut plot = |x: usize, y: usize, color: [u8; 3]| {
            if x < width && y < height {
                let i = (y * width + x) * 3;
                rgb[i..i + 3].copy_from_slice(&color);
            }
        };
        if self.display_on {
            let cursor = self.cursor_position();
            for row in 0..self.rows {
                let base = self.row_base(row) as usize;
                let oy = margin + row * cell_h;
                for x in 0..self.cols {
                    let src = (x as i32 - self.display_shift).rem_euclid(self.cols as i32) as usize;
                    let code = self.ddram[(base + src) & 0x7F];
                    let glyph = self.glyph_rows(code);
                    let ox = margin + x * cell_w;
                    for (py, bits) in glyph.iter().enumerate() {
                        for px in 0..5 {
                            if bits & (1 << px) != 0 {
                                plot(ox + px, oy + py, fg);
                            }
                        }
                    }
                    if self.cursor_on && cursor == Some((row, x)) {
                        // Underline cursor in the blank row under the glyph.
                        for px in 0..5 {
                            if self.blink_on && px % 2 == 1 {
                                continue;
                            }
                            plot(ox + px, oy + 8, cursor_color);
                        }
                    }
                }
            }
        }
        (width, height, rgb)
    }

    pub fn capture(&self, index: usize, scale: u32) -> Result<super::DisplayCapture, String> {
        let (width, height, rgb) = self.render_rgb();
        let png = encode_png(width, height, &rgb, scale)?;
        Ok(super::DisplayCapture {
            info: self.info(index),
            png,
        })
    }

    pub fn info(&self, index: usize) -> Value {
        let cursor = self
            .cursor_position()
            .map(|(row, col)| json!({"row": row, "col": col}));
        json!({
            "index": index,
            "type": "hd44780",
            "controller": "HD44780 + PCF8574",
            "address": format!("0x{:02X}", self.address),
            "cols": self.cols,
            "rows": self.rows,
            "display_on": self.display_on,
            "cursor_on": self.cursor_on,
            "blink_on": self.blink_on,
            "backlight": self.backlight,
            "text": self.text_rows(),
            "cursor": cursor,
            "transactions": self.transactions,
        })
    }

    pub fn summary(&self, index: usize) -> Value {
        let text = self.text_rows();
        json!({
            "index": index,
            "type": "hd44780",
            "address": format!("0x{:02X}", self.address),
            "cols": self.cols,
            "rows": self.rows,
            "display_on": self.display_on,
            "backlight": self.backlight,
            "text": text,
            "summary": format!(
                "HD44780 {}x{} LCD at 0x{:02X}: {} | backlight {} | text: {}",
                self.cols,
                self.rows,
                self.address,
                if self.display_on { "display on" } else { "display off" },
                if self.backlight { "on" } else { "off" },
                text.iter().map(|r| format!("{:?}", r.trim())).collect::<Vec<_>>().join(" / ")
            ),
        })
    }
}

fn display_char(code: u8) -> char {
    match code {
        0x20..=0x7E => code as char,
        0..=7 => '*',
        _ => '?',
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Emits one 4-bit pulse the way LiquidCrystal_I2C's expander does.
    fn nibble(lcd: &mut Hd44780, rs: bool, value: u8, backlight: bool) {
        let base = ((value & 0x0F) << 4)
            | if backlight { PCF_BACKLIGHT } else { 0 }
            | if rs { PCF_RS } else { 0 };
        lcd.feed(&[base]);
        lcd.feed(&[base | PCF_EN]);
        lcd.feed(&[base]);
    }

    fn send(lcd: &mut Hd44780, rs: bool, byte: u8, backlight: bool) {
        nibble(lcd, rs, byte >> 4, backlight);
        nibble(lcd, rs, byte & 0x0F, backlight);
    }

    fn power_on(lcd: &mut Hd44780) {
        lcd.feed(&[0x00]);
        for _ in 0..3 {
            nibble(lcd, false, 0x03, false);
        }
        nibble(lcd, false, 0x02, false);
        send(lcd, false, 0x28, false); // 4-bit, 2 lines, 5x8
        send(lcd, false, 0x0C, false); // display on, cursor off
        send(lcd, false, 0x06, false); // entry mode increment
    }

    #[test]
    fn init_sequence_and_text_writes_match_observed_lcd_protocol() {
        let mut lcd = Hd44780::lcd16x2(0x27);
        assert!(!lcd.display_on);
        power_on(&mut lcd);
        assert!(lcd.display_on);
        assert!(!lcd.backlight);
        send(&mut lcd, false, 0x80, true); // cursor to row 0 col 0, backlight on
        for b in "Hello LCD".bytes() {
            send(&mut lcd, true, b, true);
        }
        assert!(lcd.backlight);
        assert_eq!(lcd.text_rows(), vec!["Hello LCD".to_owned(), String::new()]);
        send(&mut lcd, false, 0xC0, true); // row 1 col 0
        for b in "Ride 123".bytes() {
            send(&mut lcd, true, b, true);
        }
        assert_eq!(
            lcd.text_rows(),
            vec!["Hello LCD".to_owned(), "Ride 123".to_owned()]
        );
        assert_eq!(lcd.cursor_position(), Some((1, 8)));
    }

    #[test]
    fn clear_home_shift_and_custom_characters_work() {
        let mut lcd = Hd44780::lcd16x2(0x27);
        power_on(&mut lcd);
        send(&mut lcd, false, 0x80, true);
        for b in "ABC".bytes() {
            send(&mut lcd, true, b, true);
        }
        // Display shift right: "ABC" moves to columns 1..3.
        send(&mut lcd, false, 0x1C, true); // S/C=1, R/L=1
        assert_eq!(lcd.text_rows()[0], " ABC".trim_end());
        // Return home then clear.
        send(&mut lcd, false, 0x02, true);
        assert_eq!(lcd.text_rows()[0], "ABC");
        send(&mut lcd, false, 0x01, true);
        assert_eq!(lcd.text_rows()[0], "");
        assert_eq!(lcd.cursor_position(), Some((0, 0)));

        // Define character 0 as a diagonal pattern.
        send(&mut lcd, false, 0x40, true);
        for row in 0..8u8 {
            send(&mut lcd, true, 1 << (row % 5), true);
        }
        send(&mut lcd, false, 0x80, true);
        send(&mut lcd, true, 0, true);
        assert_eq!(lcd.text_rows()[0], "*");
        let glyph = lcd.glyph_rows(0);
        assert_eq!(glyph[0] & 0x1F, 0x01);
        assert_eq!(glyph[1] & 0x1F, 0x02);

        // Render and make sure the PNG signature is present.
        let (w, h, rgb) = lcd.render_rgb();
        assert_eq!((w, h), (16 * 6 + 4, 2 * 9 + 4));
        assert_eq!(rgb.len(), w * h * 3);
        let png = lcd.capture(0, 8).unwrap().png;
        assert!(png.starts_with(&[0x89, b'P', b'N', b'G']));
    }

    #[test]
    fn cursor_and_blink_flags_are_decoded() {
        let mut lcd = Hd44780::lcd16x2(0x27);
        power_on(&mut lcd);
        send(&mut lcd, false, 0x0F, true); // display on, cursor on, blink on
        assert!(lcd.display_on && lcd.cursor_on && lcd.blink_on);
        send(&mut lcd, false, 0x08, true); // display off
        assert!(!lcd.display_on);
    }
}
