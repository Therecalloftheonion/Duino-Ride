//! Arduino Ride desktop entry point.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use arduino_ride::app::ArduinoRideApp;
use arduino_ride::settings::Settings;
use eframe::egui;

fn main() -> eframe::Result<()> {
    let settings =
        Settings::load_or_default(&arduino_ride::settings::config_dir().join("settings.json"));
    let width = settings.window_width.clamp(960.0, 10000.0);
    let height = settings.window_height.clamp(620.0, 10000.0);

    let icon = make_icon(128);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Arduino Ride")
            .with_app_id("arduino-ride")
            .with_inner_size([width, height])
            .with_min_inner_size([980.0, 640.0])
            .with_icon(icon),
        ..Default::default()
    };

    let initial_path = std::env::args_os().nth(1).map(std::path::PathBuf::from);
    eframe::run_native(
        "Arduino Ride",
        options,
        Box::new(move |cc| {
            Ok(Box::new(ArduinoRideApp::new_with_sketch(
                cc,
                initial_path.clone(),
            )))
        }),
    )
}

/// Draws the application icon in code: a teal rounded square with the white
/// Arduino-style infinity mark (plus and minus signs inside the loops).
fn make_icon(size: u32) -> egui::IconData {
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    let s = size as f32;

    // Sample the lemniscate-like Arduino curve once.
    let mut curve: Vec<(f32, f32)> = Vec::new();
    for i in 0..=400 {
        let t = i as f32 / 400.0 * std::f32::consts::TAU;
        let d = 1.0 + (t.sin() * t.sin());
        let x = 0.32 * t.cos() / d;
        let y = 0.36 * t.sin() * t.cos() / d;
        curve.push((x, y));
    }
    let line = |x1: f32, y1: f32, x2: f32, y2: f32, pts: &mut Vec<(f32, f32)>| {
        for i in 0..=24 {
            let t = i as f32 / 24.0;
            pts.push((x1 + (x2 - x1) * t, y1 + (y2 - y1) * t));
        }
    };
    let mut white_pts = curve.clone();
    // Plus inside the left loop
    line(-0.245, 0.0, -0.105, 0.0, &mut white_pts);
    line(-0.175, -0.07, -0.175, 0.07, &mut white_pts);
    // Minus inside the right loop
    line(0.105, 0.0, 0.245, 0.0, &mut white_pts);

    let teal = [0x00u8, 0x81, 0x84];
    for y in 0..size {
        for x in 0..size {
            // Normalized coordinates in [-1, 1], y pointing down.
            let nx = (x as f32 + 0.5) / s * 2.0 - 1.0;
            let ny = (y as f32 + 0.5) / s * 2.0 - 1.0;
            // Rounded-square mask.
            let q = 0.82f32;
            let r = 0.22f32;
            let dx = (nx.abs() - (q - r)).max(0.0);
            let dy = (ny.abs() - (q - r)).max(0.0);
            let in_bg = dx * dx + dy * dy <= r * r && nx.abs() <= q && ny.abs() <= q;
            let mut color = [0u8, 0, 0, 0];
            if in_bg {
                let mut best = f32::MAX;
                for (px, py) in &white_pts {
                    let ddx = (nx - *px) * 1.05;
                    let ddy = ny - *py;
                    let d2 = ddx * ddx + ddy * ddy;
                    if d2 < best {
                        best = d2;
                    }
                }
                let dist = best.sqrt();
                // Anti-aliased white mark.
                let mark = (0.062 - dist) / 0.016;
                let mark = mark.clamp(0.0, 1.0);
                // Slight vertical highlight for a polished look.
                let shade = 1.0 - 0.10 * ((ny + 0.8) / 1.6).clamp(0.0, 1.0);
                let bg = [
                    (teal[0] as f32 * shade) as u8,
                    ((teal[1] as f32 + 12.0) * shade).min(255.0) as u8,
                    ((teal[2] as f32 + 12.0) * shade).min(255.0) as u8,
                ];
                color = [
                    (bg[0] as f32 * (1.0 - mark) + 255.0 * mark) as u8,
                    (bg[1] as f32 * (1.0 - mark) + 255.0 * mark) as u8,
                    (bg[2] as f32 * (1.0 - mark) + 255.0 * mark) as u8,
                    255,
                ];
            }
            let idx = ((y * size + x) * 4) as usize;
            rgba[idx..idx + 4].copy_from_slice(&color);
        }
    }
    egui::IconData {
        rgba,
        width: size,
        height: size,
    }
}
