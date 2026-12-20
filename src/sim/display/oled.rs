//! SSD1306 / SH1106 monochrome OLED controller model (I2C).
//!
//! The model tracks the GDDRAM and the command state machine of the real
//! controllers, so any library that drives the display over I2C (Adafruit
//! SSD1306, U8g2, raw Wire code, ...) is reflected on the virtual screen.

use super::encode_png;
use serde_json::{json, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OledController {
    Ssd1306,
    Sh1106,
}

impl OledController {
    pub fn api_name(self) -> &'static str {
        match self {
            OledController::Ssd1306 => "ssd1306",
            OledController::Sh1106 => "sh1106",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            OledController::Ssd1306 => "SSD1306",
            OledController::Sh1106 => "SH1106",
        }
    }

    /// Column count in GDDRAM (the SH1106 has 132 columns, two of them hidden).
    pub fn columns(self) -> usize {
        match self {
            OledController::Ssd1306 => 128,
            OledController::Sh1106 => 132,
        }
    }

    /// First visible column inside GDDRAM.
    pub fn visible_offset(self) -> usize {
        match self {
            OledController::Ssd1306 => 0,
            OledController::Sh1106 => 2,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OledAddrMode {
    Horizontal,
    Vertical,
    Page,
}

impl OledAddrMode {
    pub fn label(self) -> &'static str {
        match self {
            OledAddrMode::Horizontal => "horizontal",
            OledAddrMode::Vertical => "vertical",
            OledAddrMode::Page => "page",
        }
    }
}

/// Visible width of the 0.96" OLED panels modelled here.
pub const OLED_VISIBLE_WIDTH: usize = 128;

pub struct Oled {
    pub controller: OledController,
    pub address: u8,
    /// GDDRAM columns stored (128 for SSD1306, 132 for SH1106).
    columns: usize,
    visible_offset: usize,
    /// Columns x 8 pages, one bit per pixel (bit 0 = top row of the page).
    ram: Vec<u8>,
    addr_mode: OledAddrMode,
    col_start: u8,
    col_end: u8,
    page_start: u8,
    page_end: u8,
    col: u8,
    page: u8,
    display_on: bool,
    invert: bool,
    entire_on: bool,
    contrast: u8,
    segment_remap: bool,
    com_scan_dec: bool,
    start_line: u8,
    display_offset: u8,
    // Command parser (arguments may span several I2C transactions).
    pending_code: u8,
    pending_need: u8,
    pending_got: u8,
    pending_args: [u8; 6],
    pub commands: u64,
    pub data_bytes: u64,
    pub transactions: u64,
    /// Number of visible 8-pixel rows (32 for a 128x32 panel, 64 for 128x64).
    visible_pages: usize,
}

/// Number of argument bytes that follow `command` on the SSD1306/SH1106.
fn command_arg_count(command: u8) -> u8 {
    match command {
        0x20 | 0x81 | 0x8D | 0xAD | 0xAC | 0xA8 | 0xD3 | 0xD5 | 0xD6 | 0xD9 | 0xDA | 0xDB => 1,
        0x21 | 0x22 => 2,
        0x29 | 0x2A => 5,
        0x26 | 0x27 | 0xA3 => 6,
        _ => 0,
    }
}

impl Oled {
    pub fn new(
        controller: OledController,
        address: u8,
        width: usize,
        height: usize,
    ) -> Result<Self, String> {
        if width != 128 {
            return Err(format!(
                "{} panels are modelled at 128 pixels wide (got {width})",
                controller.label()
            ));
        }
        if height == 0 || height > 64 || height % 8 != 0 {
            return Err(format!(
                "{} height must be a multiple of 8 between 8 and 64 (got {height})",
                controller.label()
            ));
        }
        let columns = controller.columns();
        Ok(Self {
            controller,
            address,
            columns,
            visible_offset: controller.visible_offset(),
            ram: vec![0u8; columns * 8],
            // The controller powers up in page addressing mode.
            addr_mode: OledAddrMode::Page,
            col_start: 0,
            col_end: 127,
            page_start: 0,
            page_end: 7,
            col: 0,
            page: 0,
            display_on: false,
            invert: false,
            entire_on: false,
            contrast: 0x7f,
            segment_remap: false,
            com_scan_dec: false,
            start_line: 0,
            display_offset: 0,
            pending_code: 0,
            pending_need: 0,
            pending_got: 0,
            pending_args: [0; 6],
            commands: 0,
            data_bytes: 0,
            transactions: 0,
            visible_pages: height / 8,
        })
    }

    pub fn ssd1306(address: u8) -> Self {
        Self::new(OledController::Ssd1306, address, 128, 64).expect("valid SSD1306 geometry")
    }

    pub fn sh1106(address: u8) -> Self {
        Self::new(OledController::Sh1106, address, 128, 64).expect("valid SH1106 geometry")
    }

    fn height(&self) -> usize {
        self.visible_pages * 8
    }

    /// Feeds one I2C master-write transaction (all bytes after the address).
    pub fn feed(&mut self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        self.transactions += 1;
        let mut need_control = true;
        let mut data_mode = false;
        let mut repeat_control = false;
        for &byte in bytes {
            if need_control {
                // Control byte: Co = bit 7, D/C# = bit 6.
                repeat_control = byte & 0x80 != 0;
                data_mode = byte & 0x40 != 0;
                need_control = false;
            } else {
                if data_mode {
                    self.write_data(byte);
                } else {
                    self.command_byte(byte);
                }
                if repeat_control {
                    need_control = true;
                }
            }
        }
    }

    fn command_byte(&mut self, byte: u8) {
        if self.pending_need > 0 {
            let slot = self.pending_got as usize;
            if slot < self.pending_args.len() {
                self.pending_args[slot] = byte;
            }
            self.pending_got += 1;
            if self.pending_got >= self.pending_need {
                let code = self.pending_code;
                let args = self.pending_args;
                let count = self.pending_got as usize;
                self.pending_need = 0;
                self.pending_got = 0;
                self.commands += 1;
                self.apply_command(code, &args[..count.min(args.len())]);
            }
            return;
        }
        let need = command_arg_count(byte);
        if need == 0 {
            self.commands += 1;
            self.apply_command(byte, &[]);
        } else {
            self.pending_code = byte;
            self.pending_need = need;
            self.pending_got = 0;
            self.pending_args = [0; 6];
        }
    }

    fn apply_command(&mut self, code: u8, args: &[u8]) {
        match code {
            0x00..=0x0F => {
                self.col = (self.col & 0xF0) | (code & 0x0F);
            }
            0x10..=0x1F => {
                self.col = (self.col & 0x0F) | ((code & 0x0F) << 4);
            }
            0x40..=0x7F => {
                self.start_line = code & 0x3F;
            }
            0xB0..=0xB7 => {
                self.page = code & 0x07;
            }
            0x20 if !args.is_empty() => {
                self.addr_mode = match args[0] & 0x03 {
                    0 => OledAddrMode::Horizontal,
                    1 => OledAddrMode::Vertical,
                    _ => OledAddrMode::Page,
                };
            }
            0x21 if args.len() >= 2 => {
                let max_col = (self.columns - 1) as u8;
                self.col_start = args[0].min(max_col);
                self.col_end = args[1].min(max_col);
                if self.col_end < self.col_start {
                    self.col_end = self.col_start;
                }
                self.col = self.col_start;
            }
            0x22 if args.len() >= 2 => {
                self.page_start = args[0].min(7);
                self.page_end = args[1].min(7);
                if self.page_end < self.page_start {
                    self.page_end = self.page_start;
                }
                self.page = self.page_start;
            }
            0x81 if !args.is_empty() => {
                self.contrast = args[0];
            }
            0xA4 => {
                self.entire_on = false;
            }
            0xA5 => {
                self.entire_on = true;
            }
            0xA6 => {
                self.invert = false;
            }
            0xA7 => {
                self.invert = true;
            }
            0xA8 if !args.is_empty() => {
                let rows = usize::from(args[0]) + 1;
                self.visible_pages = rows.div_ceil(8).clamp(1, 8);
            }
            0xA0 => {
                self.segment_remap = false;
            }
            0xA1 => {
                self.segment_remap = true;
            }
            0xAE => {
                self.display_on = false;
            }
            0xAF => {
                self.display_on = true;
            }
            0xC0 => {
                self.com_scan_dec = false;
            }
            0xC8 => {
                self.com_scan_dec = true;
            }
            0xD3 if !args.is_empty() => {
                self.display_offset = args[0] & 0x3F;
            }
            _ => {}
        }
    }

    fn write_data(&mut self, byte: u8) {
        self.data_bytes += 1;
        let col = self.col as usize;
        let page = self.page as usize;
        if col < self.columns && page < 8 {
            self.ram[page * self.columns + col] = byte;
        }
        let mode = match self.controller {
            // The SH1106 only implements page addressing, with a 132-column
            // pointer that wraps after column 131.
            OledController::Sh1106 => OledAddrMode::Page,
            OledController::Ssd1306 => self.addr_mode,
        };
        match mode {
            OledAddrMode::Horizontal => {
                if self.col >= self.col_end {
                    self.col = self.col_start;
                    if self.page >= self.page_end {
                        self.page = self.page_start;
                    } else {
                        self.page += 1;
                    }
                } else {
                    self.col += 1;
                }
            }
            OledAddrMode::Vertical => {
                if self.page >= self.page_end {
                    self.page = self.page_start;
                    if self.col >= self.col_end {
                        self.col = self.col_start;
                    } else {
                        self.col += 1;
                    }
                } else {
                    self.page += 1;
                }
            }
            OledAddrMode::Page => {
                if self.col as usize + 1 >= self.columns {
                    self.col = 0;
                } else {
                    self.col += 1;
                }
            }
        }
    }

    /// Whether a visible pixel is lit, applying the controller's scan
    /// direction, start line, offset, inversion and display on/off state.
    fn pixel_lit(&self, x: usize, y: usize) -> bool {
        if !self.display_on {
            return false;
        }
        if self.entire_on {
            return true;
        }
        let height = self.height();
        let width = OLED_VISIBLE_WIDTH;
        if x >= width || y >= height {
            return false;
        }
        // Standard library initialisation (Adafruit, U8g2) uses A1 + C8; treat
        // that as the upright orientation and mirror when the firmware picks
        // the opposite scan direction.
        let mut px = if self.segment_remap { x } else { width - 1 - x };
        let mut py = if self.com_scan_dec { y } else { height - 1 - y };
        let shift = usize::from(self.start_line) + usize::from(self.display_offset);
        py = (py + shift) % height;
        px += self.visible_offset;
        if px >= self.columns {
            return false;
        }
        let raw = self.ram[(py / 8) * self.columns + px];
        let lit = raw & (1 << (py % 8)) != 0;
        lit ^ self.invert
    }

    pub fn pixels_lit(&self) -> usize {
        let height = self.height();
        let mut count = 0;
        for y in 0..height {
            for x in 0..OLED_VISIBLE_WIDTH {
                if self.pixel_lit(x, y) {
                    count += 1;
                }
            }
        }
        count
    }

    /// Renders the visible panel to a logical RGB buffer (128 x height).
    pub fn render_rgb(&self) -> (usize, usize, Vec<u8>) {
        let width = OLED_VISIBLE_WIDTH;
        let height = self.height();
        let factor = 0.55 + 0.45 * (f32::from(self.contrast) / 255.0);
        let on = [
            (138.0 * factor).round().clamp(0.0, 255.0) as u8,
            (216.0 * factor).round().clamp(0.0, 255.0) as u8,
            (255.0 * factor).round().clamp(0.0, 255.0) as u8,
        ];
        let off = [5u8, 8, 14];
        let mut rgb = vec![0u8; width * height * 3];
        for y in 0..height {
            for x in 0..width {
                let color = if self.pixel_lit(x, y) { on } else { off };
                let i = (y * width + x) * 3;
                rgb[i..i + 3].copy_from_slice(&color);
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
        json!({
            "index": index,
            "type": self.controller.api_name(),
            "controller": self.controller.label(),
            "address": format!("0x{:02X}", self.address),
            "width": OLED_VISIBLE_WIDTH,
            "height": self.height(),
            "display_on": self.display_on,
            "invert": self.invert,
            "contrast": self.contrast,
            "pixels_lit": self.pixels_lit(),
            "addressing": self.addr_mode.label(),
            "transactions": self.transactions,
        })
    }

    pub fn summary(&self, index: usize) -> Value {
        json!({
            "index": index,
            "type": self.controller.api_name(),
            "address": format!("0x{:02X}", self.address),
            "width": OLED_VISIBLE_WIDTH,
            "height": self.height(),
            "display_on": self.display_on,
            "pixels_lit": self.pixels_lit(),
            "summary": format!(
                "{} {}x{} OLED at 0x{:02X}: {} ({} pixels lit)",
                self.controller.label(),
                OLED_VISIBLE_WIDTH,
                self.height(),
                self.address,
                if self.display_on { "display on" } else { "display off" },
                self.pixels_lit()
            ),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run_init(oled: &mut Oled) {
        // Typical SSD1306 initialisation as issued by Adafruit_SSD1306.
        oled.feed(&[0x00, 0xAE, 0xD5, 0x80, 0xA8, 0x3F]);
        oled.feed(&[0x00, 0xD3, 0x00, 0x40, 0x8D, 0x14]);
        oled.feed(&[0x00, 0x20, 0x00, 0xA1, 0xC8]);
        oled.feed(&[0x00, 0xDA, 0x12, 0x81, 0xCF]);
        oled.feed(&[0x00, 0xA4, 0xA6, 0x2E, 0xAF]);
        oled.feed(&[0x00, 0x21, 0x00, 0x7F]);
        oled.feed(&[0x00, 0x22, 0x00, 0x07]);
    }

    #[test]
    fn ssd1306_init_and_horizontal_write_sets_pixels() {
        let mut oled = Oled::ssd1306(0x3C);
        assert!(!oled.display_on);
        run_init(&mut oled);
        assert!(oled.display_on);
        assert_eq!(oled.addr_mode, OledAddrMode::Horizontal);
        // First display() transaction: control 0x40 then 31 data bytes.
        let mut tx = vec![0x40u8];
        tx.extend(std::iter::repeat_n(0xFFu8, 31));
        oled.feed(&tx);
        // 31 pixels of column 0, then column 1..; first 8 rows of x=0..30 lit.
        for x in 0..31 {
            assert!(oled.pixel_lit(x, 0), "x={x} y=0");
            assert!(oled.pixel_lit(x, 7), "x={x} y=7");
            assert!(!oled.pixel_lit(x, 8), "x={x} y=8");
        }
        assert!(!oled.pixel_lit(31, 0));
        assert_eq!(oled.pixels_lit(), 31 * 8);
    }

    #[test]
    fn command_arguments_span_transactions_and_page_addressing_works() {
        let mut oled = Oled::ssd1306(0x3C);
        // Page-mode writes as used by U8g2: command bytes split arbitrarily.
        oled.feed(&[0x00, 0xAE, 0xA1, 0xC8, 0xAF, 0xB0, 0x00, 0x10]);
        assert!(oled.display_on);
        assert_eq!(oled.addr_mode, OledAddrMode::Page);
        // Bit 0 of column 0, page 0.
        oled.feed(&[0x40, 0x01]);
        assert!(oled.pixel_lit(0, 0));
        assert!(!oled.pixel_lit(1, 0));
        // Move to page 2, column 3.
        oled.feed(&[0x00, 0xB2, 0x03, 0x10]);
        oled.feed(&[0x40, 0x80]);
        assert!(oled.pixel_lit(3, 16 + 7));
        assert_eq!(oled.pixels_lit(), 2);
    }

    #[test]
    fn sh1106_has_column_offset_and_honours_invert_and_display_off() {
        let mut oled = Oled::sh1106(0x3C);
        oled.feed(&[0x00, 0xAE, 0xA1, 0xC8, 0xAF, 0xB0, 0x02, 0x10]);
        oled.feed(&[0x40, 0xFF]);
        // Column 2 is the first visible pixel.
        assert!(oled.pixel_lit(0, 0));
        assert!(!oled.pixel_lit(1, 0));
        oled.feed(&[0x00, 0xA7]);
        assert!(!oled.pixel_lit(0, 0));
        assert!(oled.pixel_lit(1, 0));
        oled.feed(&[0x00, 0xAE]);
        assert_eq!(oled.pixels_lit(), 0);
        assert!(!oled.pixel_lit(0, 0));
    }

    #[test]
    fn render_produces_rgb_buffer_of_expected_size() {
        let mut oled = Oled::ssd1306(0x3C);
        run_init(&mut oled);
        oled.feed(&[0x40, 0xFF]);
        let (w, h, rgb) = oled.render_rgb();
        assert_eq!((w, h), (128, 64));
        assert_eq!(rgb.len(), 128 * 64 * 3);
        let png = oled.capture(0, 4).unwrap().png;
        assert!(png.starts_with(&[0x89, b'P', b'N', b'G']));
    }
}
