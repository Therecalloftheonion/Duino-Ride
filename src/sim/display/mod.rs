//! Simulation of the classic 5x7 character LCD and its I2C backpack, plus
//! PNG rendering of the virtual display.

pub mod font5x7;
pub mod lcd;
pub mod oled;

pub use lcd::Hd44780;
pub use oled::{Oled, OledAddrMode, OledController};

use image::{ImageFormat, RgbImage};
use std::io::Cursor;

/// A rendered display image plus machine-readable metadata.
#[derive(Clone, Debug)]
pub struct DisplayCapture {
    pub info: serde_json::Value,
    pub png: Vec<u8>,
}

/// Encodes a logical RGB buffer as a PNG, upscaling with nearest-neighbour
/// pixels so individual pixels stay crisp and visible to a vision model.
pub fn encode_png(width: usize, height: usize, rgb: &[u8], scale: u32) -> Result<Vec<u8>, String> {
    if width == 0 || height == 0 || rgb.len() != width * height * 3 {
        return Err("internal error: RGB buffer size does not match its dimensions".to_owned());
    }
    let scale = scale.clamp(1, 12) as usize;
    let out_w = width * scale;
    let out_h = height * scale;
    let mut img = RgbImage::new(out_w as u32, out_h as u32);
    for y in 0..height {
        for x in 0..width {
            let i = (y * width + x) * 3;
            let px = image::Rgb([rgb[i], rgb[i + 1], rgb[i + 2]]);
            for dy in 0..scale {
                for dx in 0..scale {
                    img.put_pixel((x * scale + dx) as u32, (y * scale + dy) as u32, px);
                }
            }
        }
    }
    let mut out = Vec::new();
    img.write_to(&mut Cursor::new(&mut out), ImageFormat::Png)
        .map_err(|e| format!("PNG encoding failed: {e}"))?;
    Ok(out)
}
