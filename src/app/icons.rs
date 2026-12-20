//! Crisp vector icons painted directly with egui (no icon font required).

use eframe::egui::epaint::{CubicBezierShape, PathStroke};
use eframe::egui::{
    pos2, vec2, Color32, CornerRadius, Painter, Pos2, Rect, Shape, Stroke, StrokeKind,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Logo,
    ArduinoText,
    Check,
    Upload,
    Bug,
    Terminal,
    Desktop,
    Folder,
    FolderOpen,
    Board,
    Library,
    Search,
    Plotter,
    Monitor,
    ChevronDown,
    ChevronRight,
    ChevronUp,
    Close,
    Add,
    Refresh,
    Install,
    Update,
    Trash,
    Settings,
    More,
    Clear,
    Copy,
    Send,
    Stop,
    Save,
    File,
    Sketch,
    Info,
    Warning,
    Error,
    Success,
    Clock,
    External,
    Port,
    Play,
    Pause,
    Wifi,
    Undo,
    Redo,
    Find,
    Code,
    Format,
    Archive,
    Zip,
    Compile,
    SelectAll,
    Cloud,
    Command,
    PlusCircle,
    MinusCircle,
}

/// Paints `icon` scaled into `rect` (usually a 18-22 px square).
pub fn paint_icon(painter: &Painter, rect: Rect, icon: Icon, color: Color32, width: f32) {
    let w = rect.width();
    let h = rect.height();
    let s = w.min(h) / 24.0;
    let px = |x: f32, y: f32| pos2(rect.left() + x / 24.0 * w, rect.top() + y / 24.0 * h);
    let stroke = Stroke::new((width * s).max(1.0), color);
    let seg = |x1: f32, y1: f32, x2: f32, y2: f32| {
        painter.line_segment([px(x1, y1), px(x2, y2)], stroke);
    };
    let poly = |pts: &[(f32, f32)]| {
        let points: Vec<Pos2> = pts.iter().map(|&(x, y)| px(x, y)).collect();
        painter.add(Shape::line(points, PathStroke::from(stroke)));
    };
    let fill_poly = |pts: &[(f32, f32)]| {
        let points: Vec<Pos2> = pts.iter().map(|&(x, y)| px(x, y)).collect();
        painter.add(Shape::convex_polygon(points, color, Stroke::NONE));
    };
    let circle = |cx: f32, cy: f32, r: f32| {
        painter.circle_stroke(px(cx, cy), r * s, stroke);
    };
    let dot = |cx: f32, cy: f32, r: f32| {
        painter.circle_filled(px(cx, cy), r * s, color);
    };
    let rrect = |x1: f32, y1: f32, x2: f32, y2: f32, r: f32| {
        painter.rect_stroke(
            Rect::from_min_max(px(x1, y1), px(x2, y2)),
            CornerRadius::same((r * s) as u8),
            stroke,
            StrokeKind::Inside,
        );
    };
    let rfill = |x1: f32, y1: f32, x2: f32, y2: f32, r: f32| {
        painter.rect_filled(
            Rect::from_min_max(px(x1, y1), px(x2, y2)),
            CornerRadius::same((r * s) as u8),
            color,
        );
    };

    match icon {
        Icon::Logo | Icon::ArduinoText => paint_arduino_logo(painter, rect, color),
        Icon::Check => {
            poly(&[(4.5, 12.5), (9.5, 17.5), (19.5, 6.5)]);
        }
        Icon::Upload => {
            seg(4.0, 12.0, 19.0, 12.0);
            poly(&[(13.0, 6.0), (19.0, 12.0), (13.0, 18.0)]);
        }
        Icon::Bug => {
            painter.add(Shape::ellipse_stroke(
                px(12.0, 13.5),
                vec2(4.2 * s, 5.5 * s),
                stroke,
            ));
            circle(12.0, 7.5, 2.2);
            seg(10.4, 5.9, 8.8, 3.6);
            seg(13.6, 5.9, 15.2, 3.6);
            seg(7.8, 11.0, 4.0, 9.0);
            seg(7.6, 14.0, 3.2, 14.0);
            seg(7.8, 17.0, 4.0, 19.0);
            seg(16.2, 11.0, 20.0, 9.0);
            seg(16.4, 14.0, 20.8, 14.0);
            seg(16.2, 17.0, 20.0, 19.0);
            seg(12.0, 11.0, 12.0, 18.5);
        }
        Icon::Folder | Icon::FolderOpen => {
            poly(&[
                (3.0, 7.0),
                (9.0, 7.0),
                (11.0, 9.0),
                (21.0, 9.0),
                (21.0, 19.0),
                (3.0, 19.0),
                (3.0, 7.0),
            ]);
            if icon == Icon::FolderOpen {
                seg(3.0, 10.0, 21.0, 10.0);
            }
        }
        Icon::Board => {
            rrect(3.5, 5.5, 20.5, 18.5, 1.5);
            rrect(8.5, 10.0, 15.5, 14.5, 1.0);
            seg(6.5, 2.5, 6.5, 5.5);
            seg(12.0, 2.5, 12.0, 5.5);
            seg(17.5, 2.5, 17.5, 5.5);
            seg(6.5, 18.5, 6.5, 21.5);
            seg(12.0, 18.5, 12.0, 21.5);
            seg(17.5, 18.5, 17.5, 21.5);
            dot(6.2, 8.2, 0.7);
        }
        Icon::Library => {
            rrect(4.0, 4.0, 7.4, 20.0, 0.8);
            rrect(8.8, 4.0, 12.2, 20.0, 0.8);
            painter.add(Shape::line(
                vec![
                    px(14.0, 19.3),
                    px(16.4, 4.8),
                    px(19.6, 5.4),
                    px(17.2, 20.0),
                    px(14.0, 19.3),
                ],
                PathStroke::from(stroke),
            ));
        }
        Icon::Search | Icon::Find => {
            circle(10.5, 10.5, 6.0);
            seg(15.0, 15.0, 20.0, 20.0);
            if icon == Icon::Find {
                seg(7.8, 10.5, 13.2, 10.5);
                seg(10.5, 7.8, 10.5, 13.2);
            }
        }
        Icon::Plotter => {
            poly(&[
                (2.0, 12.0),
                (7.0, 12.0),
                (9.5, 5.0),
                (13.0, 19.0),
                (15.5, 12.0),
                (22.0, 12.0),
            ]);
        }
        Icon::Desktop => {
            rrect(3.0, 4.0, 21.0, 16.5, 2.0);
            seg(12.0, 16.5, 12.0, 20.0);
            seg(7.5, 20.5, 16.5, 20.5);
        }
        Icon::Monitor | Icon::Terminal => {
            rrect(2.5, 4.5, 21.5, 19.5, 2.0);
            poly(&[(6.5, 9.0), (10.5, 12.0), (6.5, 15.0)]);
            seg(12.5, 15.0, 17.5, 15.0);
        }
        Icon::ChevronDown => poly(&[(6.0, 9.0), (12.0, 15.0), (18.0, 9.0)]),
        Icon::ChevronRight => poly(&[(9.0, 6.0), (15.0, 12.0), (9.0, 18.0)]),
        Icon::ChevronUp => poly(&[(6.0, 15.0), (12.0, 9.0), (18.0, 15.0)]),
        Icon::Close => {
            seg(6.0, 6.0, 18.0, 18.0);
            seg(18.0, 6.0, 6.0, 18.0);
        }
        Icon::Add | Icon::PlusCircle => {
            seg(12.0, 5.0, 12.0, 19.0);
            seg(5.0, 12.0, 19.0, 12.0);
            if icon == Icon::PlusCircle {
                circle(12.0, 12.0, 9.5);
            }
        }
        Icon::MinusCircle => {
            seg(5.0, 12.0, 19.0, 12.0);
            circle(12.0, 12.0, 9.5);
        }
        Icon::Refresh | Icon::Update => {
            let arc = |r: f32, a0: f32, a1: f32| -> Vec<Pos2> {
                let mut pts = Vec::new();
                let steps = 28;
                for i in 0..=steps {
                    let t = a0 + (a1 - a0) * (i as f32 / steps as f32);
                    pts.push(px(12.0 + r * t.cos(), 12.0 + r * t.sin()));
                }
                pts
            };
            painter.add(Shape::line(arc(7.2, -2.5, 1.3), PathStroke::from(stroke)));
            // Arrow head at the arc end (~ 1.3 rad)
            let a = 1.3f32;
            let tip = (12.0 + 7.2 * a.cos(), 12.0 + 7.2 * a.sin());
            poly(&[
                (tip.0 + 3.4, tip.1 - 0.2),
                (tip.0, tip.1),
                (tip.0 + 0.9, tip.1 + 3.6),
            ]);
            if icon == Icon::Update {
                seg(12.0, 8.0, 12.0, 15.5);
                poly(&[(8.8, 12.5), (12.0, 15.7), (15.2, 12.5)]);
            }
        }
        Icon::Install => {
            seg(12.0, 3.5, 12.0, 15.0);
            poly(&[(7.2, 10.5), (12.0, 15.3), (16.8, 10.5)]);
            seg(4.5, 20.0, 19.5, 20.0);
        }
        Icon::Trash => {
            seg(4.0, 6.5, 20.0, 6.5);
            poly(&[(9.0, 6.5), (9.5, 4.0), (14.5, 4.0), (15.0, 6.5)]);
            poly(&[(6.0, 6.5), (7.2, 20.0), (16.8, 20.0), (18.0, 6.5)]);
            seg(10.0, 10.0, 10.3, 16.5);
            seg(14.0, 10.0, 13.7, 16.5);
        }
        Icon::Settings => {
            circle(12.0, 12.0, 3.2);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::TAU / 8.0;
                let (sx, sy) = (a.cos(), a.sin());
                seg(
                    12.0 + 6.9 * sx,
                    12.0 + 6.9 * sy,
                    12.0 + 9.0 * sx,
                    12.0 + 9.0 * sy,
                );
            }
            circle(12.0, 12.0, 7.2);
        }
        Icon::More => {
            dot(5.5, 12.0, 1.6);
            dot(12.0, 12.0, 1.6);
            dot(18.5, 12.0, 1.6);
        }
        Icon::Clear => {
            seg(4.0, 6.0, 15.0, 6.0);
            seg(4.0, 12.0, 12.0, 12.0);
            seg(4.0, 18.0, 13.0, 18.0);
            seg(15.0, 12.0, 20.5, 17.5);
            seg(20.5, 12.0, 15.0, 17.5);
        }
        Icon::Copy => {
            rrect(8.0, 8.0, 20.0, 20.0, 1.5);
            poly(&[
                (5.0, 16.0),
                (4.0, 16.0),
                (4.0, 4.0),
                (16.0, 4.0),
                (16.0, 5.0),
            ]);
        }
        Icon::Send => {
            poly(&[
                (3.0, 11.0),
                (21.0, 4.0),
                (15.0, 20.0),
                (11.5, 13.0),
                (3.0, 11.0),
            ]);
            seg(11.5, 13.0, 21.0, 4.0);
        }
        Icon::Stop => {
            rfill(6.0, 6.0, 18.0, 18.0, 1.5);
        }
        Icon::Play => fill_poly(&[(7.0, 4.5), (19.5, 12.0), (7.0, 19.5)]),
        Icon::Pause => {
            rfill(6.0, 5.0, 10.0, 19.0, 1.0);
            rfill(14.0, 5.0, 18.0, 19.0, 1.0);
        }
        Icon::Save => {
            poly(&[
                (4.0, 4.0),
                (16.5, 4.0),
                (20.0, 7.5),
                (20.0, 20.0),
                (4.0, 20.0),
                (4.0, 4.0),
            ]);
            rrect(7.5, 4.0, 15.0, 9.0, 0.5);
            rrect(7.0, 13.0, 17.0, 20.0, 0.5);
        }
        Icon::File | Icon::Sketch | Icon::Code => {
            poly(&[
                (5.0, 3.0),
                (14.0, 3.0),
                (19.0, 8.0),
                (19.0, 21.0),
                (5.0, 21.0),
                (5.0, 3.0),
            ]);
            poly(&[(14.0, 3.0), (14.0, 8.0), (19.0, 8.0)]);
            if icon == Icon::Sketch || icon == Icon::Code {
                poly(&[(10.5, 11.5), (7.5, 14.5), (10.5, 17.5)]);
                poly(&[(13.5, 11.5), (16.5, 14.5), (13.5, 17.5)]);
                if icon == Icon::Code {
                    seg(12.8, 11.0, 11.2, 18.0);
                }
            }
        }
        Icon::Info | Icon::Warning | Icon::Error | Icon::Success => {
            circle(12.0, 12.0, 9.3);
            match icon {
                Icon::Info => {
                    dot(12.0, 7.7, 1.05);
                    seg(12.0, 11.0, 12.0, 16.8);
                }
                Icon::Warning => {
                    seg(12.0, 7.0, 12.0, 13.0);
                    dot(12.0, 16.5, 1.05);
                }
                Icon::Error => {
                    seg(8.5, 8.5, 15.5, 15.5);
                    seg(15.5, 8.5, 8.5, 15.5);
                }
                Icon::Success => poly(&[(7.5, 12.3), (10.8, 15.6), (16.5, 8.8)]),
                _ => {}
            }
        }
        Icon::Clock => {
            circle(12.0, 12.0, 9.0);
            poly(&[(12.0, 6.8), (12.0, 12.2), (15.8, 14.4)]);
        }
        Icon::External => {
            poly(&[(13.0, 4.0), (20.0, 4.0), (20.0, 11.0)]);
            seg(20.0, 4.0, 11.0, 13.0);
            poly(&[
                (17.0, 14.0),
                (17.0, 20.0),
                (4.0, 20.0),
                (4.0, 7.0),
                (10.0, 7.0),
            ]);
        }
        Icon::Port => {
            rrect(4.0, 4.0, 20.0, 10.0, 1.2);
            seg(8.0, 10.0, 8.0, 15.0);
            seg(12.0, 10.0, 12.0, 15.0);
            seg(16.0, 10.0, 16.0, 15.0);
            poly(&[
                (7.0, 15.0),
                (17.0, 15.0),
                (19.0, 18.0),
                (19.0, 21.0),
                (5.0, 21.0),
                (5.0, 18.0),
                (7.0, 15.0),
            ]);
        }
        Icon::Wifi => {
            let arc = |r: f32| -> Vec<Pos2> {
                let mut pts = Vec::new();
                for i in 0..=18 {
                    let t = -2.36 + 1.57 * (i as f32 / 18.0);
                    pts.push(px(12.0 + r * t.cos(), 17.5 + r * t.sin()));
                }
                pts
            };
            painter.add(Shape::line(arc(4.5), PathStroke::from(stroke)));
            painter.add(Shape::line(arc(8.0), PathStroke::from(stroke)));
            painter.add(Shape::line(arc(11.5), PathStroke::from(stroke)));
            dot(12.0, 18.0, 1.2);
        }
        Icon::Undo | Icon::Redo => {
            let dir = if icon == Icon::Undo { 1.0 } else { -1.0 };
            let pts = vec![
                px(12.0 - 3.0 * dir, 18.0),
                px(12.0 - 7.5 * dir, 18.0),
                px(12.0 - 9.0 * dir, 11.0),
                px(12.0 - 4.0 * dir, 6.0),
                px(12.0 + 4.5 * dir, 6.0),
                px(12.0 + 8.0 * dir, 10.5),
            ];
            painter.add(Shape::line(pts, PathStroke::from(stroke)));
            let ax = 12.0 + 1.5 * dir;
            let ay = 11.0;
            poly(&[
                (ax, ay),
                (ax + 3.0 * dir, ay - 1.5),
                (ax + 3.0 * dir, ay + 3.4),
            ]);
        }
        Icon::Format => {
            seg(4.0, 6.0, 20.0, 6.0);
            seg(4.0, 11.0, 15.0, 11.0);
            seg(4.0, 16.0, 18.0, 16.0);
            seg(4.0, 21.0, 11.0, 21.0);
        }
        Icon::Archive | Icon::Zip => {
            rrect(3.5, 4.5, 20.5, 20.0, 1.5);
            seg(3.5, 9.0, 20.5, 9.0);
            seg(10.0, 4.5, 10.0, 9.0);
            seg(14.0, 4.5, 14.0, 9.0);
            rrect(10.5, 12.0, 13.5, 15.5, 0.5);
        }
        Icon::Compile => {
            circle(12.0, 12.0, 9.3);
            poly(&[(8.0, 12.4), (11.0, 15.4), (16.5, 8.8)]);
        }
        Icon::SelectAll => {
            rrect(4.0, 4.0, 20.0, 20.0, 2.0);
            rrect(8.0, 8.0, 16.0, 16.0, 1.0);
        }
        Icon::Cloud => {
            circle(9.0, 13.0, 3.6);
            circle(13.5, 11.0, 4.6);
            circle(17.0, 14.0, 3.0);
            seg(9.0, 16.6, 17.0, 17.0);
        }
        Icon::Command => {
            circle(8.0, 8.0, 2.6);
            circle(16.0, 8.0, 2.6);
            circle(8.0, 16.0, 2.6);
            circle(16.0, 16.0, 2.6);
            seg(10.6, 8.0, 13.4, 8.0);
            seg(10.6, 16.0, 13.4, 16.0);
            seg(8.0, 10.6, 8.0, 13.4);
            seg(16.0, 10.6, 16.0, 13.4);
        }
    }
}

/// The Arduino infinity logo with the plus and minus signs.
pub fn paint_arduino_logo(painter: &Painter, rect: Rect, color: Color32) {
    let w = rect.width();
    let h = rect.height();
    let s = w.min(h) / 24.0;
    let px = |x: f32, y: f32| pos2(rect.left() + x / 24.0 * w, rect.top() + y / 24.0 * h);
    let stroke = Stroke::new((2.15 * s).max(1.4), color);
    let path = CubicBezierShape::from_points_stroke(
        [px(12.0, 12.0), px(8.5, 4.0), px(2.0, 5.2), px(2.0, 12.0)],
        false,
        Color32::TRANSPARENT,
        stroke,
    );
    painter.add(path);
    painter.add(CubicBezierShape::from_points_stroke(
        [px(2.0, 12.0), px(2.0, 18.8), px(8.5, 20.0), px(12.0, 12.0)],
        false,
        Color32::TRANSPARENT,
        stroke,
    ));
    painter.add(CubicBezierShape::from_points_stroke(
        [px(12.0, 12.0), px(15.5, 4.0), px(22.0, 5.2), px(22.0, 12.0)],
        false,
        Color32::TRANSPARENT,
        stroke,
    ));
    painter.add(CubicBezierShape::from_points_stroke(
        [
            px(22.0, 12.0),
            px(22.0, 18.8),
            px(15.5, 20.0),
            px(12.0, 12.0),
        ],
        false,
        Color32::TRANSPARENT,
        stroke,
    ));
    // Plus inside the left loop.
    let plus_stroke = Stroke::new((1.9 * s).max(1.2), color);
    painter.line_segment([px(5.7, 11.3), px(9.4, 11.3)], plus_stroke);
    painter.line_segment([px(7.55, 9.5), px(7.55, 13.1)], plus_stroke);
    // Minus inside the right loop.
    painter.line_segment([px(14.8, 11.3), px(18.5, 11.3)], plus_stroke);
}

/// Draws the "Arduino" logotype next to the infinity mark.
pub fn paint_arduino_wordmark(painter: &Painter, rect: Rect, color: Color32) {
    // The mark occupies the left square; the word sits to its right.
    let mark = Rect::from_min_size(rect.min, vec2(rect.height(), rect.height()));
    paint_arduino_logo(painter, mark, color);
    let font = crate::app::theme::bold(rect.height() * 0.82);
    let pos = pos2(rect.left() + rect.height() * 1.18, rect.center().y);
    painter.text(
        pos,
        eframe::egui::Align2::LEFT_CENTER,
        "ARDUINO",
        font,
        color,
    );
}
