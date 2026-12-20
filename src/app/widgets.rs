//! Small custom-drawn widgets that give Arduino Ride its own polished look.

use crate::app::icons::{paint_icon, Icon};
use crate::app::theme::{font, semibold, Palette};
use eframe::egui::{
    pos2, vec2, Align2, Button, Color32, CornerRadius, CursorIcon, Frame, Margin, Response,
    RichText, Sense, Stroke, StrokeKind, TextEdit, Ui,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonKind {
    Primary,
    Secondary,
    Ghost,
    Outline,
    Danger,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputKind {
    Normal,
    Search,
    Error,
}

fn finish(response: Response, enabled: bool, tooltip: &str) -> Response {
    let response = if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    };
    if !tooltip.is_empty() {
        response.on_hover_text(tooltip)
    } else {
        response
    }
}

/// Standard text button. Returns the raw `Response`; check `clicked() && enabled`.
pub fn button(
    ui: &mut Ui,
    pal: &Palette,
    label: &str,
    kind: ButtonKind,
    enabled: bool,
) -> Response {
    button_ext(ui, pal, None, label, kind, enabled, 0.0, 30.0, 14.0)
}

pub fn icon_text_button(
    ui: &mut Ui,
    pal: &Palette,
    icon: Icon,
    label: &str,
    kind: ButtonKind,
    enabled: bool,
    min_width: f32,
) -> Response {
    button_ext(
        ui,
        pal,
        Some(icon),
        label,
        kind,
        enabled,
        min_width,
        30.0,
        13.5,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn button_ext(
    ui: &mut Ui,
    pal: &Palette,
    icon: Option<Icon>,
    label: &str,
    kind: ButtonKind,
    enabled: bool,
    min_width: f32,
    height: f32,
    font_size: f32,
) -> Response {
    let text_w = if label.is_empty() {
        0.0
    } else {
        ui.painter()
            .layout_no_wrap(label.to_owned(), semibold(font_size), pal.text)
            .size()
            .x
    };
    let icon_w = if icon.is_some() { font_size + 4.0 } else { 0.0 };
    let gap = if icon.is_some() && !label.is_empty() {
        6.0
    } else {
        0.0
    };
    let pad_x = 14.0;
    let width = (text_w + icon_w + gap + pad_x * 2.0).max(min_width);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), sense);
    let hovered = enabled && response.hovered();
    let pressed = enabled && response.is_pointer_button_down_on();

    let (fill, fg, stroke, _stroke_col) = match kind {
        ButtonKind::Primary => {
            let fill = if !enabled {
                pal.accent.gamma_multiply(0.35)
            } else if pressed {
                pal.accent_hover
            } else if hovered {
                pal.accent_hover
            } else {
                pal.accent
            };
            (fill, pal.accent_fg, Stroke::NONE, Color32::TRANSPARENT)
        }
        ButtonKind::Secondary => {
            let fill = if hovered || pressed {
                pal.accent.gamma_multiply(0.18)
            } else if enabled {
                pal.accent.gamma_multiply(0.10)
            } else {
                Color32::TRANSPARENT
            };
            let fg = if enabled { pal.accent } else { pal.text_faint };
            (
                fill,
                fg,
                Stroke::new(1.0, fg.gamma_multiply(0.55)),
                Color32::TRANSPARENT,
            )
        }
        ButtonKind::Ghost => {
            let fill = if hovered || pressed {
                pal.hover_bg
            } else {
                Color32::TRANSPARENT
            };
            let fg = if enabled { pal.text } else { pal.text_faint };
            (fill, fg, Stroke::NONE, Color32::TRANSPARENT)
        }
        ButtonKind::Outline => {
            let fill = if hovered || pressed {
                pal.hover_bg
            } else {
                pal.card_bg
            };
            let fg = if enabled { pal.text } else { pal.text_faint };
            (
                fill,
                fg,
                Stroke::new(
                    1.0,
                    if hovered {
                        pal.accent
                    } else {
                        pal.border_strong
                    },
                ),
                Color32::TRANSPARENT,
            )
        }
        ButtonKind::Danger => {
            let fill = if !enabled {
                pal.error.gamma_multiply(0.4)
            } else if hovered || pressed {
                pal.error.gamma_multiply(0.85)
            } else {
                pal.error
            };
            (fill, Color32::WHITE, Stroke::NONE, Color32::TRANSPARENT)
        }
    };
    let painter = ui.painter_at(rect);
    painter.rect(
        rect,
        CornerRadius::same(4),
        fill,
        stroke,
        StrokeKind::Inside,
    );

    let content_w = icon_w + gap + text_w;
    let start_x = rect.center().x - content_w / 2.0;
    if let Some(ic) = icon {
        let icon_rect = eframe::egui::Rect::from_center_size(
            pos2(start_x + icon_w / 2.0, rect.center().y),
            vec2(font_size + 3.0, font_size + 3.0),
        );
        paint_icon(&painter, icon_rect, ic, fg, 2.0);
    }
    if !label.is_empty() {
        painter.text(
            pos2(start_x + icon_w + gap, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            semibold(font_size),
            fg,
        );
    }
    response
}

/// Compact 28x28 ghost icon button (toolbars, panel headers, close buttons).
pub fn icon_button(
    ui: &mut Ui,
    pal: &Palette,
    icon: Icon,
    tooltip: &str,
    enabled: bool,
    size: f32,
) -> Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(vec2(size, size), sense);
    let hovered = enabled && response.hovered();
    let pressed = enabled && response.is_pointer_button_down_on();
    let painter = ui.painter_at(rect);
    if hovered || pressed {
        painter.rect_filled(
            rect,
            CornerRadius::same(4),
            if pressed {
                pal.selected_bg
            } else {
                pal.hover_bg
            },
        );
    }
    let color = if enabled { pal.text } else { pal.text_faint };
    let icon_size = size * 0.64;
    paint_icon(
        &painter,
        eframe::egui::Rect::from_center_size(rect.center(), vec2(icon_size, icon_size)),
        icon,
        color,
        1.9,
    );
    finish(response, enabled, tooltip)
}

/// Flat icon button with pre-colored icon (for activity bar, headers).
pub fn tinted_icon_button(
    ui: &mut Ui,
    _pal: &Palette,
    icon: Icon,
    tooltip: &str,
    enabled: bool,
    size: f32,
    color: Color32,
    hover_bg: Color32,
) -> Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(vec2(size, size), sense);
    let painter = ui.painter_at(rect);
    if enabled && (response.hovered() || response.is_pointer_button_down_on()) {
        painter.rect_filled(rect, CornerRadius::same(4), hover_bg);
    }
    let icon_size = size * 0.64;
    paint_icon(
        &painter,
        eframe::egui::Rect::from_center_size(rect.center(), vec2(icon_size, icon_size)),
        icon,
        color,
        1.9,
    );
    finish(response, enabled, tooltip)
}

/// Round toolbar button on the teal/dark toolbar, Arduino IDE 2.x style.
pub fn toolbar_round_button(
    ui: &mut Ui,
    pal: &Palette,
    icon: Icon,
    tooltip: &str,
    toggled: bool,
    enabled: bool,
    diameter: f32,
) -> Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(vec2(diameter, diameter), sense);
    let hovered = enabled && response.hovered();
    let pressed = enabled && response.is_pointer_button_down_on();
    let painter = ui.painter_at(rect);
    let center = rect.center();
    let radius = diameter / 2.0;

    let (bg, fg) = if !enabled {
        (
            pal.toolbar_btn.gamma_multiply(0.45),
            pal.toolbar_fg.gamma_multiply(0.55),
        )
    } else if toggled {
        (pal.toolbar_toggle, pal.toolbar_toggle_fg)
    } else if pressed {
        (pal.toolbar_btn_hover, pal.toolbar_btn_fg)
    } else if hovered {
        (pal.toolbar_btn_hover, pal.toolbar_btn_fg)
    } else {
        (pal.toolbar_btn, pal.toolbar_btn_fg)
    };
    painter.circle_filled(center, radius, bg);
    if enabled && !toggled {
        let ring = if pal.dark {
            pal.toolbar_fg.gamma_multiply(0.18)
        } else {
            Color32::from_white_alpha(38)
        };
        painter.circle_stroke(center, radius - 1.0, Stroke::new(1.5, ring));
    }
    let icon_size = diameter * 0.52;
    paint_icon(
        &painter,
        eframe::egui::Rect::from_center_size(center, vec2(icon_size, icon_size)),
        icon,
        fg,
        2.25,
    );
    finish(response, enabled, tooltip)
}

pub fn pill(
    ui: &mut Ui,
    _pal: &Palette,
    text: &str,
    bg: Color32,
    fg: Color32,
    font_size: f32,
) -> Response {
    let font_id = semibold(font_size);
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font_id, fg);
    let size = vec2(galley.size().x + 14.0, galley.size().y + 5.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::same(3), bg);
    painter.galley(
        pos2(
            rect.center().x - galley.size().x / 2.0,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        fg,
    );
    response
}

/// Selectable chip / filter tab.
pub fn chip(ui: &mut Ui, pal: &Palette, label: &str, selected: bool) -> Response {
    let font_id = semibold(12.5);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font_id, pal.text);
    let (rect, response) =
        ui.allocate_exact_size(vec2(galley.size().x + 22.0, 26.0), Sense::click());
    let hovered = response.hovered();
    let bg = if selected {
        pal.accent
    } else if hovered {
        pal.hover_bg
    } else {
        Color32::TRANSPARENT
    };
    let fg = if selected { pal.accent_fg } else { pal.text };
    let stroke = if selected {
        Stroke::NONE
    } else {
        Stroke::new(1.0, pal.border)
    };
    let painter = ui.painter_at(rect);
    painter.rect(rect, CornerRadius::same(13), bg, stroke, StrokeKind::Inside);
    let pos = pos2(
        rect.center().x - galley.size().x / 2.0,
        rect.center().y - galley.size().y / 2.0,
    );
    let g = ui
        .painter()
        .layout_no_wrap(label.to_owned(), semibold(12.5), fg);
    let _ = pos;
    painter.galley(
        pos2(
            rect.center().x - g.size().x / 2.0,
            rect.center().y - g.size().y / 2.0,
        ),
        g,
        fg,
    );
    response.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn link(ui: &mut Ui, pal: &Palette, label: &str) -> Response {
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), semibold(12.5), pal.accent);
    let (rect, response) = ui.allocate_exact_size(galley.size() + vec2(2.0, 2.0), Sense::click());
    let hovered = response.hovered();
    let painter = ui.painter_at(rect);
    let color = if hovered {
        pal.accent_hover
    } else {
        pal.accent
    };
    painter.galley(rect.min, galley, color);
    if hovered {
        painter.line_segment(
            [
                pos2(rect.left(), rect.bottom() - 0.5),
                pos2(rect.right(), rect.bottom() - 0.5),
            ],
            Stroke::new(1.0, color),
        );
    }
    response.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn input_frame(pal: &Palette, kind: InputKind) -> Frame {
    let border = match kind {
        InputKind::Normal => pal.input_border,
        InputKind::Search => pal.input_border,
        InputKind::Error => pal.error,
    };
    Frame::NONE
        .fill(pal.input_bg)
        .stroke(Stroke::new(1.0, border))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(Margin::symmetric(8, 5))
}

/// Styled single-line text field with optional leading search icon.
pub fn text_field(
    ui: &mut Ui,
    pal: &Palette,
    id_salt: &str,
    value: &mut String,
    hint: &str,
    width: f32,
    kind: InputKind,
) -> Response {
    let frame = input_frame(pal, kind);
    let inner = frame.show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if kind == InputKind::Search {
                let (r, _) = ui.allocate_exact_size(vec2(15.0, 15.0), Sense::hover());
                paint_icon(ui.painter(), r, Icon::Search, pal.text_muted, 1.8);
            }
            let edit = TextEdit::singleline(value)
                .id(eframe::egui::Id::unique(id_salt))
                .frame(Frame::NONE)
                .desired_width(
                    (width
                        - if kind == InputKind::Search {
                            40.0
                        } else {
                            18.0
                        })
                    .max(20.0),
                )
                .hint_text(RichText::new(hint).color(pal.text_faint).font(font(13.0)))
                .text_color(pal.text)
                .align(eframe::egui::Align2::LEFT_CENTER);
            ui.add(edit)
        })
        .inner
    });
    inner.inner
}

/// Standard egui button with themed primary styling (for dialogs).
pub fn primary_button(ui: &mut Ui, pal: &Palette, label: &str) -> Response {
    ui.add(
        Button::new(
            RichText::new(label)
                .font(semibold(13.5))
                .color(pal.accent_fg),
        )
        .fill(pal.accent)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(4)),
    )
}

pub fn secondary_button(ui: &mut Ui, pal: &Palette, label: &str) -> Response {
    ui.add(
        Button::new(RichText::new(label).font(semibold(13.5)).color(pal.accent))
            .fill(Color32::TRANSPARENT)
            .stroke(Stroke::new(1.0, pal.accent))
            .corner_radius(CornerRadius::same(4)),
    )
}

pub fn danger_button(ui: &mut Ui, pal: &Palette, label: &str) -> Response {
    ui.add(
        Button::new(
            RichText::new(label)
                .font(semibold(13.5))
                .color(Color32::WHITE),
        )
        .fill(pal.error)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(4)),
    )
}

pub fn hsep(ui: &mut Ui, pal: &Palette) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, 1.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::ZERO, pal.border);
}
