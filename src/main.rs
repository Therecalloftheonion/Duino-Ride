//! Duino Ride desktop entry point.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use duino_ride::app::DuinoRideApp;
use duino_ride::settings::Settings;
use eframe::egui;

fn main() -> eframe::Result<()> {
    let settings =
        Settings::load_or_default(&duino_ride::settings::config_dir().join("settings.json"));
    let width = settings.window_width.clamp(960.0, 10000.0);
    let height = settings.window_height.clamp(620.0, 10000.0);

    let icon = make_icon(128);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Duino Ride")
            .with_app_id("duino-ride")
            .with_inner_size([width, height])
            .with_min_inner_size([980.0, 640.0])
            .with_icon(icon),
        ..Default::default()
    };

    let initial_path = std::env::args_os().nth(1).map(std::path::PathBuf::from);
    eframe::run_native(
        "Duino Ride",
        options,
        Box::new(move |cc| {
            Ok(Box::new(DuinoRideApp::new_with_sketch(
                cc,
                initial_path.clone(),
            )))
        }),
    )
}

/// Draws the Duino Ride application icon in code: a teal rounded square with
/// a white "D" bowl and stem enclosing a forward play triangle.
fn make_icon(size: u32) -> egui::IconData {
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    let s = size as f32;
    let teal = [0x00u8, 0x81, 0x84];
    let samples = 4u32;
    let inv_samples = 1.0 / (samples * samples) as f32;
    for y in 0..size {
        for x in 0..size {
            let mut acc = [0f32; 4];
            for sy in 0..samples {
                for sx in 0..samples {
                    let fx = (x as f32 + (sx as f32 + 0.5) / samples as f32) / s;
                    let fy = (y as f32 + (sy as f32 + 0.5) / samples as f32) / s;
                    let nx = fx * 2.0 - 1.0;
                    let ny = fy * 2.0 - 1.0;
                    let c = icon_sample(nx, ny, teal);
                    for k in 0..4 {
                        acc[k] += c[k] * inv_samples;
                    }
                }
            }
            let idx = ((y * size + x) * 4) as usize;
            for k in 0..4 {
                rgba[idx + k] = acc[k].round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    egui::IconData {
        rgba,
        width: size,
        height: size,
    }
}

fn icon_sample(nx: f32, ny: f32, teal: [u8; 3]) -> [f32; 4] {
    // Rounded-square mask.
    let q = 0.82f32;
    let r = 0.22f32;
    let dx = (nx.abs() - (q - r)).max(0.0);
    let dy = (ny.abs() - (q - r)).max(0.0);
    let inside = dx * dx + dy * dy <= r * r && nx.abs() <= q && ny.abs() <= q;
    if !inside {
        return [0.0, 0.0, 0.0, 0.0];
    }
    let shade = 1.0 - 0.10 * ((ny + 0.8) / 1.6).clamp(0.0, 1.0);
    let bg = [
        teal[0] as f32 * shade,
        ((teal[1] as f32 + 12.0) * shade).min(255.0),
        ((teal[2] as f32 + 12.0) * shade).min(255.0),
    ];
    let mark = if in_duino_mark(nx, ny) { 1.0 } else { 0.0 };
    [
        bg[0] * (1.0 - mark) + 255.0 * mark,
        bg[1] * (1.0 - mark) + 255.0 * mark,
        bg[2] * (1.0 - mark) + 255.0 * mark,
        255.0,
    ]
}

fn dist_to_segment(x: f32, y: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let vx = bx - ax;
    let vy = by - ay;
    let wx = x - ax;
    let wy = y - ay;
    let len2 = vx * vx + vy * vy;
    let t = if len2 > 0.0 {
        ((wx * vx + wy * vy) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let cx = ax + vx * t - x;
    let cy = ay + vy * t - y;
    (cx * cx + cy * cy).sqrt()
}

fn in_triangle(px: f32, py: f32, a: (f32, f32), b: (f32, f32), c: (f32, f32)) -> bool {
    let d1 = (px - b.0) * (a.1 - b.1) - (a.0 - b.0) * (py - b.1);
    let d2 = (px - c.0) * (b.1 - c.1) - (b.0 - c.0) * (py - c.1);
    let d3 = (px - a.0) * (c.1 - a.1) - (c.0 - a.0) * (py - a.1);
    let neg = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
    let pos = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
    !(neg && pos)
}

fn in_duino_mark(x: f32, y: f32) -> bool {
    let stem_x = -0.15f32;
    let half = 0.085f32;
    // "D" stem (capsule around a vertical segment).
    if dist_to_segment(x, y, stem_x, -0.27, stem_x, 0.27) <= half {
        return true;
    }
    // "D" bowl: right half of a ring centred on the stem.
    let cx = x - stem_x;
    if cx >= 0.0 {
        let radius = 0.34f32;
        let dist = (cx * cx + y * y).sqrt();
        if (dist - radius).abs() <= half {
            return true;
        }
    }
    // Forward play triangle inside the bowl.
    in_triangle(x, y, (-0.07, -0.105), (-0.07, 0.105), (0.06, 0.0))
}
