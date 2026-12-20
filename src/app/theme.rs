//! Arduino IDE 2.x colour palettes (light + dark) and egui style setup.

use crate::settings::ThemeMode;
use crate::syntax::StyleKind;
use eframe::egui::{self, Color32, FontFamily, FontId, Stroke, TextStyle, Visuals};
use std::sync::Arc;

pub fn bold_family() -> FontFamily {
    FontFamily::Name(Arc::from("bold"))
}

pub fn semibold_family() -> FontFamily {
    FontFamily::Name(Arc::from("semibold"))
}

pub fn font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, bold_family())
}

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, semibold_family())
}

pub fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

#[inline]
pub fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

#[inline]
pub fn rgba(hex: u32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied((hex >> 16) as u8, (hex >> 8) as u8, hex as u8, alpha)
}

#[derive(Clone, Debug)]
pub struct Palette {
    pub dark: bool,
    // Chrome
    pub toolbar_bg: Color32,
    pub toolbar_fg: Color32,
    pub toolbar_btn: Color32,
    pub toolbar_btn_hover: Color32,
    pub toolbar_btn_fg: Color32,
    pub toolbar_secondary_fg: Color32,
    pub toolbar_toggle: Color32,
    pub toolbar_toggle_fg: Color32,
    pub dropdown_bg: Color32,
    pub dropdown_fg: Color32,
    pub dropdown_border: Color32,
    // Panels
    pub bg: Color32,
    pub panel_bg: Color32,
    pub side_bg: Color32,
    pub activity_bg: Color32,
    pub activity_fg: Color32,
    pub activity_muted: Color32,
    pub activity_active: Color32,
    pub text: Color32,
    pub text_muted: Color32,
    pub text_faint: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_fg: Color32,
    pub hover_bg: Color32,
    pub selected_bg: Color32,
    pub card_bg: Color32,
    pub input_bg: Color32,
    pub input_border: Color32,
    // Editor / tabs
    pub editor_bg: Color32,
    pub editor_fg: Color32,
    pub gutter_bg: Color32,
    pub gutter_fg: Color32,
    pub gutter_active: Color32,
    pub line_highlight: Color32,
    pub selection: Color32,
    pub tabbar_bg: Color32,
    pub tab_bg: Color32,
    pub tab_active_bg: Color32,
    pub tab_active_fg: Color32,
    pub tab_inactive_fg: Color32,
    pub tab_hover_bg: Color32,
    // Output & status
    pub output_bg: Color32,
    pub output_fg: Color32,
    pub status_bg: Color32,
    pub status_fg: Color32,
    // Semantic
    pub error: Color32,
    pub error_bg: Color32,
    pub warning: Color32,
    pub warning_bg: Color32,
    pub success: Color32,
    pub success_bg: Color32,
    pub info: Color32,
    pub info_bg: Color32,
    pub scrollbar: Color32,
    // Syntax
    pub syn_plain: Color32,
    pub syn_comment: Color32,
    pub syn_keyword: Color32,
    pub syn_control: Color32,
    pub syn_function: Color32,
    pub syn_preprocessor: Color32,
    pub syn_string: Color32,
    pub syn_number: Color32,
    pub syn_operator: Color32,
    pub syn_punctuation: Color32,
    pub syn_key: Color32,
    // Example curve colours for the plotter
    pub plot_colors: [Color32; 8],
}

impl Palette {
    pub fn light() -> Self {
        Self {
            dark: false,
            toolbar_bg: rgb(0x006d70),
            toolbar_fg: rgb(0xf7f9f9),
            toolbar_btn: rgb(0x008184),
            toolbar_btn_hover: rgb(0x0a9a9d),
            toolbar_btn_fg: rgb(0xf7f9f9),
            toolbar_secondary_fg: rgb(0xdae3e3),
            toolbar_toggle: rgb(0xf1c40f),
            toolbar_toggle_fg: rgb(0x1f272a),
            dropdown_bg: rgb(0xffffff),
            dropdown_fg: rgb(0x4e5b61),
            dropdown_border: rgb(0x7fcbcd),
            bg: rgb(0xffffff),
            panel_bg: rgb(0xf7f9f9),
            side_bg: rgb(0xf7f9f9),
            activity_bg: rgb(0xecf1f1),
            activity_fg: rgb(0x4e5b61),
            activity_muted: rgb(0x9fb0b2),
            activity_active: rgb(0x008184),
            text: rgb(0x4e5b61),
            text_muted: rgb(0x7e8c90),
            text_faint: rgb(0xa9b6b8),
            border: rgb(0xdae3e3),
            border_strong: rgb(0xbdc7c7),
            accent: rgb(0x008184),
            accent_hover: rgb(0x005c5f),
            accent_fg: rgb(0xf7f9f9),
            hover_bg: rgb(0xecf1f1),
            selected_bg: rgb(0xd7eded),
            card_bg: rgb(0xffffff),
            input_bg: rgb(0xffffff),
            input_border: rgb(0xdae3e3),
            editor_bg: rgb(0xffffff),
            editor_fg: rgb(0x434f54),
            gutter_bg: rgb(0xffffff),
            gutter_fg: rgb(0x9aa8ab),
            gutter_active: rgb(0x4e5b61),
            line_highlight: rgb(0xf3f7f7),
            selection: rgba(0x7fcbcd, 0xc0),
            tabbar_bg: rgb(0xecf1f1),
            tab_bg: rgb(0xecf1f1),
            tab_active_bg: rgb(0xffffff),
            tab_active_fg: rgb(0x2f3a3f),
            tab_inactive_fg: rgb(0x6b7a7e),
            tab_hover_bg: rgb(0xe2ebeb),
            output_bg: rgb(0x000000),
            output_fg: rgb(0xffffff),
            status_bg: rgb(0x006d70),
            status_fg: rgb(0xf7f9f9),
            error: rgb(0xd9534f),
            error_bg: rgba(0xd9534f, 0x22),
            warning: rgb(0xe08a00),
            warning_bg: rgba(0xf1c40f, 0x24),
            success: rgb(0x1e9e6a),
            success_bg: rgba(0x1e9e6a, 0x1e),
            info: rgb(0x008184),
            info_bg: rgba(0x008184, 0x18),
            scrollbar: rgba(0x4e5b61, 0x50),
            syn_plain: rgb(0x434f54),
            syn_comment: rgb(0x95a5a6),
            syn_keyword: rgb(0x00979d),
            syn_control: rgb(0x728e00),
            syn_function: rgb(0xd35400),
            syn_preprocessor: rgb(0x9e846d),
            syn_string: rgb(0x005c5f),
            syn_number: rgb(0xd35400),
            syn_operator: rgb(0x434f54),
            syn_punctuation: rgb(0x434f54),
            syn_key: rgb(0x008184),
            plot_colors: [
                rgb(0x008184),
                rgb(0xd35400),
                rgb(0x728e00),
                rgb(0x9b59b6),
                rgb(0xc0392b),
                rgb(0x2980b9),
                rgb(0xe67e22),
                rgb(0x16a085),
            ],
        }
    }

    pub fn dark() -> Self {
        Self {
            dark: true,
            toolbar_bg: rgb(0x171e21),
            toolbar_fg: rgb(0xdae3e3),
            toolbar_btn: rgb(0x0ca1a6),
            toolbar_btn_hover: rgb(0x7fcbcd),
            toolbar_btn_fg: rgb(0x0b1416),
            toolbar_secondary_fg: rgb(0xdae3e3),
            toolbar_toggle: rgb(0xf1c40f),
            toolbar_toggle_fg: rgb(0x1f272a),
            dropdown_bg: rgb(0x2c353a),
            dropdown_fg: rgb(0xdae3e3),
            dropdown_border: rgb(0x7fcbcd),
            bg: rgb(0x1f272a),
            panel_bg: rgb(0x171e21),
            side_bg: rgb(0x101618),
            activity_bg: rgb(0x171e21),
            activity_fg: rgb(0xdae3e3),
            activity_muted: rgb(0x4e5b61),
            activity_active: rgb(0x0ca1a6),
            text: rgb(0xdae3e3),
            text_muted: rgb(0x93a2a6),
            text_faint: rgb(0x5f6f73),
            border: rgb(0x2c353a),
            border_strong: rgb(0x434f54),
            accent: rgb(0x0ca1a6),
            accent_hover: rgb(0x7fcbcd),
            accent_fg: rgb(0x101618),
            hover_bg: rgb(0x1f272a),
            selected_bg: rgba(0x0ca1a6, 0x40),
            card_bg: rgb(0x171e21),
            input_bg: rgb(0x000000),
            input_border: rgb(0x2c353a),
            editor_bg: rgb(0x1f272a),
            editor_fg: rgb(0xdae3e3),
            gutter_bg: rgb(0x1f272a),
            gutter_fg: rgb(0x5c6b6f),
            gutter_active: rgb(0xdae3e3),
            line_highlight: rgb(0x263136),
            selection: rgba(0x008184, 0x99),
            tabbar_bg: rgb(0x171e21),
            tab_bg: rgb(0x171e21),
            tab_active_bg: rgb(0x1f272a),
            tab_active_fg: rgb(0xdae3e3),
            tab_inactive_fg: rgb(0x8fa0a4),
            tab_hover_bg: rgb(0x232d31),
            output_bg: rgb(0x000000),
            output_fg: rgb(0xffffff),
            status_bg: rgb(0x171e21),
            status_fg: rgb(0xdae3e3),
            error: rgb(0xdf7365),
            error_bg: rgba(0xdf7365, 0x24),
            warning: rgb(0xf1c40f),
            warning_bg: rgba(0xf1c40f, 0x1e),
            success: rgb(0x2ecc8f),
            success_bg: rgba(0x2ecc8f, 0x1f),
            info: rgb(0x0ca1a6),
            info_bg: rgba(0x0ca1a6, 0x22),
            scrollbar: rgba(0xdae3e3, 0x45),
            syn_plain: rgb(0xdae3e3),
            syn_comment: rgb(0x7f8c8d),
            syn_keyword: rgb(0x0ca1a6),
            syn_control: rgb(0xc586c0),
            syn_function: rgb(0xf39c12),
            syn_preprocessor: rgb(0x569cd6),
            syn_string: rgb(0x7fcbcd),
            syn_number: rgb(0xf39c12),
            syn_operator: rgb(0xdae3e3),
            syn_punctuation: rgb(0xdae3e3),
            syn_key: rgb(0x7fcbcd),
            plot_colors: [
                rgb(0x0ca1a6),
                rgb(0xf39c12),
                rgb(0xa8d44d),
                rgb(0xc586c0),
                rgb(0xdf7365),
                rgb(0x569cd6),
                rgb(0x7fcbcd),
                rgb(0xf1c40f),
            ],
        }
    }

    pub fn for_mode(mode: ThemeMode, system_dark: bool) -> Self {
        match mode {
            ThemeMode::Light => Self::light(),
            ThemeMode::Dark => Self::dark(),
            ThemeMode::System => {
                if system_dark {
                    Self::dark()
                } else {
                    Self::light()
                }
            }
        }
    }

    pub fn syntax(&self, kind: StyleKind) -> Color32 {
        match kind {
            StyleKind::Plain => self.syn_plain,
            StyleKind::Comment => self.syn_comment,
            StyleKind::Keyword => self.syn_keyword,
            StyleKind::Control => self.syn_control,
            StyleKind::Function => self.syn_function,
            StyleKind::Preprocessor => self.syn_preprocessor,
            StyleKind::String => self.syn_string,
            StyleKind::Number => self.syn_number,
            StyleKind::Operator => self.syn_operator,
            StyleKind::Punctuation => self.syn_punctuation,
            StyleKind::PropertyKey => self.syn_key,
        }
    }

    pub fn apply(&self, ctx: &egui::Context, editor_font_size: f32, interface_scale: f32) {
        let mut visuals = if self.dark {
            Visuals::dark()
        } else {
            Visuals::light()
        };
        visuals.panel_fill = self.panel_bg;
        visuals.window_fill = self.panel_bg;
        visuals.extreme_bg_color = self.input_bg;
        visuals.faint_bg_color = self.hover_bg;
        visuals.override_text_color = Some(self.text);
        visuals.hyperlink_color = self.accent;
        visuals.window_stroke = Stroke::new(1.0, self.border_strong);
        visuals.selection.bg_fill = self.selection;
        visuals.selection.stroke = Stroke::new(1.0, self.text);
        visuals.widgets.noninteractive.bg_fill = self.panel_bg;
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, self.border);
        visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, self.text);
        visuals.widgets.inactive.bg_fill = self.card_bg;
        visuals.widgets.inactive.weak_bg_fill = self.input_bg;
        visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, self.input_border);
        visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, self.text);
        visuals.widgets.hovered.bg_fill = self.hover_bg;
        visuals.widgets.hovered.weak_bg_fill = self.hover_bg;
        visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, self.accent);
        visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, self.text);
        visuals.widgets.active.bg_fill = self.selected_bg;
        visuals.widgets.active.weak_bg_fill = self.selected_bg;
        visuals.widgets.active.bg_stroke = Stroke::new(1.0, self.accent);
        visuals.widgets.active.fg_stroke = Stroke::new(1.0, self.text);
        visuals.widgets.open.bg_fill = self.hover_bg;
        visuals.widgets.open.bg_stroke = Stroke::new(1.0, self.border);
        visuals.window_corner_radius = egui::CornerRadius::same(6);
        visuals.menu_corner_radius = egui::CornerRadius::same(4);

        let scale = (interface_scale / 100.0).clamp(0.75, 2.0);
        let mut style = (*ctx.global_style()).clone();
        style.visuals = visuals;
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.button_padding = egui::vec2(10.0, 5.0);
        style.spacing.menu_margin = egui::Margin::same(6);
        style.spacing.scroll = egui::style::ScrollStyle::solid();
        style.spacing.scroll.bar_width = 9.0;
        style.spacing.scroll.floating = false;
        style.text_styles = [
            (TextStyle::Heading, bold(18.0 * scale)),
            (TextStyle::Body, font(13.5 * scale)),
            (TextStyle::Button, semibold(13.5 * scale)),
            (TextStyle::Small, font(11.0 * scale)),
            (TextStyle::Monospace, mono(editor_font_size)),
        ]
        .into();
        style.interaction.selectable_labels = false;
        ctx.all_styles_mut(|target| *target = style.clone());
        ctx.set_theme(if self.dark {
            egui::ThemePreference::Dark
        } else {
            egui::ThemePreference::Light
        });
    }
}
