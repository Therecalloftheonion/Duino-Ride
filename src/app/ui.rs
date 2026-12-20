//! Root layout: menu bar, toolbar, activity bar, sidebar, bottom dock,
//! editor workspace, status bar, dialogs and toast notifications.

use super::icons::{paint_icon, Icon};
use super::theme::{font, semibold};
use super::widgets::pill;
use super::ArduinoRideApp;
use eframe::egui::{
    pos2, vec2, Align, CentralPanel, Color32, CornerRadius, Frame, Id, Layout, Margin, Panel, Rect,
    RichText, Sense, Stroke, StrokeKind, Ui,
};

impl ArduinoRideApp {
    pub fn render_ui(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let pal = self.palette.clone();

        // ---- Top: menu bar ------------------------------------------------
        Panel::top("arduino-ride-menubar")
            .exact_size(30.0)
            .show_separator_line(false)
            .frame(
                Frame::NONE
                    .fill(pal.panel_bg)
                    .inner_margin(Margin::symmetric(8, 2)),
            )
            .show(ui, |ui| {
                self.render_menu_bar(ui);
            });

        // ---- Top: toolbar --------------------------------------------------
        Panel::top("arduino-ride-toolbar")
            .exact_size(54.0)
            .show_separator_line(false)
            .frame(Frame::NONE.fill(pal.toolbar_bg))
            .show(ui, |ui| {
                self.render_toolbar(ui);
            });

        // ---- Bottom: status bar -------------------------------------------
        Panel::bottom("arduino-ride-statusbar")
            .exact_size(26.0)
            .show_separator_line(false)
            .frame(Frame::NONE.fill(pal.status_bg))
            .show(ui, |ui| {
                self.render_status_bar(ui);
            });

        // ---- Left: activity bar --------------------------------------------
        Panel::left("arduino-ride-activitybar")
            .exact_size(48.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::NONE.fill(pal.activity_bg))
            .show(ui, |ui| {
                self.render_activity_bar(ui);
            });

        // ---- Left: sidebar --------------------------------------------------
        if self.sidebar_open {
            Panel::left("arduino-ride-sidebar")
                .resizable(true)
                .default_size(self.settings.sidebar_width.clamp(230.0, 640.0))
                .size_range(230.0..=640.0)
                .show_separator_line(false)
                .frame(Frame::NONE.fill(pal.side_bg))
                .show(ui, |ui| {
                    self.render_sidebar(ui);
                });
        }

        // ---- Bottom: output / serial dock ------------------------------------
        if self.output.visible {
            Panel::bottom("arduino-ride-bottomdock")
                .resizable(true)
                .default_size(self.settings.bottom_panel_height.clamp(140.0, 600.0))
                .size_range(140.0..=600.0)
                .show_separator_line(false)
                .frame(Frame::NONE.fill(pal.panel_bg))
                .show(ui, |ui| {
                    self.render_bottom(ui);
                });
        }

        // ---- Center: editor workspace ----------------------------------------
        CentralPanel::no_frame().show(ui, |ui| {
            self.render_workspace(ui);
        });

        // ---- Overlays ---------------------------------------------------------
        // Toasts sit below modal dialogs so important dialog buttons are never
        // covered by a notification.
        self.render_toasts(&ctx);
        self.render_dialogs(&ctx);

        // Remember resizable panel sizes for the next launch.
        if self.sidebar_open {
            let id = ui
                .scope_id()
                .with_salt(eframe::egui::IdSalt::new("arduino-ride-sidebar"));
            if let Some(state) = eframe::egui::PanelState::load(&ctx, id) {
                self.settings.sidebar_width = state.size().x.clamp(230.0, 640.0);
            }
        }
        if self.output.visible {
            let id = ui
                .scope_id()
                .with_salt(eframe::egui::IdSalt::new("arduino-ride-bottomdock"));
            if let Some(state) = eframe::egui::PanelState::load(&ctx, id) {
                self.settings.bottom_panel_height = state.size().y.clamp(140.0, 600.0);
            }
        }
    }

    fn render_status_bar(&mut self, ui: &mut Ui) {
        let pal = self.palette.clone();
        let rect = ui.max_rect();
        let painter = ui.painter_at(rect);
        if !pal.dark {
            // subtle top highlight for light teal status bar
            painter.line_segment(
                [rect.left_top(), rect.right_top()],
                Stroke::new(1.0, Color32::from_black_alpha(30)),
            );
        } else {
            painter.line_segment(
                [rect.left_top(), rect.right_top()],
                Stroke::new(1.0, pal.border),
            );
        }

        ui.horizontal_centered(|ui| {
            ui.add_space(8.0);
            // Left: busy indicator or board + port summary.
            if let Some(label) = &self.output.busy_label {
                ui.spinner();
                ui.label(
                    RichText::new(label)
                        .font(semibold(12.0))
                        .color(pal.status_fg),
                );
            } else {
                let (board_name, port) = match (&self.boards_config.board, &self.boards_config.port)
                {
                    (Some(b), Some(p)) => (b.name.clone(), Some(p.address.clone())),
                    (Some(b), None) => (b.name.clone(), None),
                    (None, Some(p)) => ("Select Board".to_owned(), Some(p.address.clone())),
                    (None, None) => ("Select Board".to_owned(), None),
                };
                let mut text = board_name;
                if let Some(port) = port {
                    text.push_str(" on ");
                    text.push_str(&port);
                }
                let mut full = text;
                if let Some(version) = &self.cli_version {
                    let _ = version;
                }
                if self.compiling {
                    full.push_str("  •  Compiling...");
                } else if self.uploading {
                    full.push_str("  •  Uploading...");
                }
                ui.label(RichText::new(full).font(font(12.0)).color(pal.status_fg));
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(8.0);
                // Notification bell + count
                let count = self.toasts.len();
                if count > 0 {
                    let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                    paint_icon(ui.painter(), r, Icon::Info, pal.status_fg, 2.0);
                    ui.label(
                        RichText::new(count.to_string())
                            .font(semibold(12.0))
                            .color(pal.status_fg),
                    );
                    ui.add_space(6.0);
                }
                // Problem counters
                let errors = self.output.error_count();
                let warnings = self.output.warning_count();
                if warnings > 0 {
                    let (r, _) = ui.allocate_exact_size(vec2(15.0, 15.0), Sense::hover());
                    paint_icon(ui.painter(), r, Icon::Warning, pal.warning, 2.0);
                    ui.label(
                        RichText::new(warnings.to_string())
                            .font(semibold(12.0))
                            .color(pal.status_fg),
                    );
                }
                if errors > 0 {
                    let (r, _) = ui.allocate_exact_size(vec2(15.0, 15.0), Sense::hover());
                    paint_icon(ui.painter(), r, Icon::Error, pal.error, 2.0);
                    ui.label(
                        RichText::new(errors.to_string())
                            .font(semibold(12.0))
                            .color(pal.status_fg),
                    );
                }
                ui.add_space(8.0);
                ui.label(
                    RichText::new("Arduino Ride")
                        .font(font(12.0))
                        .color(pal.status_fg.gamma_multiply(0.85)),
                );
                ui.add_space(10.0);
                if let Some(file) = self.active_file() {
                    ui.label(
                        RichText::new(format!(
                            "Ln {}, Col {}",
                            file.cursor_line.max(1),
                            file.cursor_col.max(1)
                        ))
                        .font(font(12.0))
                        .color(pal.status_fg),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(match file.path.extension().and_then(|e| e.to_str()) {
                            Some("ino") | Some("pde") | Some("cpp") | Some("c") | Some("h") => {
                                "C++"
                            }
                            Some("json") => "JSON",
                            Some("md") => "Markdown",
                            _ => "Plain Text",
                        })
                        .font(font(12.0))
                        .color(pal.status_fg.gamma_multiply(0.85)),
                    );
                }
            });
        });
    }

    // A small reusable info block for the welcome screen / empty states.
    pub fn welcome_badge(&self, ui: &mut Ui, text: &str, bg: Color32, fg: Color32) {
        let galley = ui
            .painter()
            .layout_no_wrap(text.to_owned(), semibold(11.5), fg);
        let (rect, _) = ui.allocate_exact_size(vec2(galley.size().x + 16.0, 22.0), Sense::hover());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, CornerRadius::same(11), bg);
        painter.galley(
            pos2(
                rect.center().x - galley.size().x / 2.0,
                rect.center().y - galley.size().y / 2.0,
            ),
            galley,
            fg,
        );
        let _ = (pill, Id::unique("noop"), Rect::ZERO, StrokeKind::Inside);
    }
}
