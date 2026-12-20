//! The Arduino toolbar: Verify, Upload, Debug, board selector and serial toggles.

use super::icons::Icon;
use super::theme::{semibold, Palette};
use super::widgets::toolbar_round_button;
use super::ArduinoRideApp;
use eframe::egui::{self, Align, Color32, CornerRadius, Layout, RichText, Stroke, Ui};

impl ArduinoRideApp {
    pub fn render_toolbar(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let pal = self.palette.clone();
        let rect = ui.max_rect();
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, CornerRadius::ZERO, pal.toolbar_bg);
        if pal.dark {
            painter.line_segment(
                [rect.left_bottom(), rect.right_bottom()],
                Stroke::new(1.0, pal.border),
            );
        }

        let enabled_base = self.sketch.is_some() && self.cli.is_some();

        ui.allocate_ui_at_rect_compat(rect, |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                ui.add_space(14.0);

                // Verify
                let verify = toolbar_round_button(
                    ui,
                    &pal,
                    Icon::Check,
                    "Verify (Ctrl+R) · Shift-click to clean build",
                    self.compiling,
                    enabled_base && !self.uploading,
                    34.0,
                );
                if verify.clicked() {
                    let clean = ui.input(|i| i.modifiers.shift);
                    self.start_verify(clean, false, &ctx);
                }
                // Upload
                let upload = toolbar_round_button(
                    ui,
                    &pal,
                    Icon::Upload,
                    "Upload (Ctrl+U)",
                    self.uploading,
                    enabled_base && !self.compiling,
                    34.0,
                );
                if upload.clicked() {
                    self.start_upload(false, &ctx);
                }
                // Debug (toggles the Debug view)
                let debug_active =
                    self.sidebar_open && self.sidebar_view == super::state::SidebarView::Debug;
                let debug =
                    toolbar_round_button(ui, &pal, Icon::Bug, "Debug", debug_active, true, 34.0);
                if debug.clicked() {
                    self.show_sidebar_view(super::state::SidebarView::Debug, &ctx);
                }

                ui.add_space(8.0);

                // Board / port selector
                let label = match (&self.boards_config.board, &self.boards_config.port) {
                    (Some(b), _) => b.name.clone(),
                    (None, _) => "Select Board".to_owned(),
                };
                let text_w = ui
                    .painter()
                    .layout_no_wrap(label.clone(), semibold(14.5), pal.dropdown_fg)
                    .size()
                    .x;
                let combo_w = (text_w + 58.0).clamp(210.0, 420.0);
                ui.scope(|ui| {
                    let v = &mut ui.style_mut().visuals.widgets;
                    v.inactive.weak_bg_fill = pal.dropdown_bg;
                    v.inactive.bg_fill = pal.dropdown_bg;
                    v.inactive.bg_stroke = Stroke::new(1.0, pal.dropdown_border);
                    v.inactive.fg_stroke = Stroke::new(1.0, pal.dropdown_fg);
                    v.hovered.weak_bg_fill = pal.dropdown_bg;
                    v.hovered.bg_fill = pal.dropdown_bg;
                    v.hovered.bg_stroke = Stroke::new(1.5, pal.dropdown_border);
                    v.hovered.fg_stroke = Stroke::new(1.0, pal.dropdown_fg);
                    v.active.weak_bg_fill = pal.dropdown_bg;
                    v.active.bg_fill = pal.dropdown_bg;
                    v.active.bg_stroke = Stroke::new(1.5, pal.accent);
                    v.active.fg_stroke = Stroke::new(1.0, pal.dropdown_fg);
                    v.open.weak_bg_fill = pal.dropdown_bg;
                    v.open.bg_fill = pal.dropdown_bg;
                    v.open.bg_stroke = Stroke::new(1.5, pal.dropdown_border);
                    v.open.fg_stroke = Stroke::new(1.0, pal.dropdown_fg);
                    egui::ComboBox::from_id_salt("toolbar-board-selector")
                        .width(combo_w)
                        .height(380.0)
                        .selected_text(
                            RichText::new(label.clone())
                                .font(semibold(14.5))
                                .color(pal.dropdown_fg),
                        )
                        .show_ui(ui, |ui| {
                            self.board_selector_contents(ui, &ctx, &pal);
                        });
                });

                // Busy label next to board selector
                if self.compiling {
                    ui.add_space(4.0);
                    ui.spinner();
                    ui.label(
                        RichText::new("Compiling...")
                            .font(semibold(13.0))
                            .color(pal.toolbar_fg),
                    );
                } else if self.uploading {
                    ui.add_space(4.0);
                    ui.spinner();
                    ui.label(
                        RichText::new("Uploading...")
                            .font(semibold(13.0))
                            .color(pal.toolbar_fg),
                    );
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_space(14.0);
                    let plotter = toolbar_round_button(
                        ui,
                        &pal,
                        Icon::Plotter,
                        "Serial Plotter (Ctrl+Shift+L)",
                        self.serial.plotter_requested,
                        true,
                        34.0,
                    );
                    if plotter.clicked() {
                        self.toggle_serial_plotter(&ctx);
                    }
                    let monitor = toolbar_round_button(
                        ui,
                        &pal,
                        Icon::Monitor,
                        "Serial Monitor (Ctrl+Shift+M)",
                        self.serial.monitor_requested,
                        true,
                        34.0,
                    );
                    if monitor.clicked() {
                        self.toggle_serial_monitor(&ctx);
                    }
                });
            });
        });
    }

    fn board_selector_contents(&mut self, ui: &mut Ui, ctx: &egui::Context, pal: &Palette) {
        let current_board = self.boards_config.fqbn().map(str::to_owned);
        let current_port = self.boards_config.port.as_ref().map(|p| p.address.clone());
        let boards = self.boards.clone();
        let ports = self.ports.clone();

        ui.set_min_width(380.0);
        {
            let style = ui.style_mut();
            style.visuals.override_text_color = Some(pal.text);
            let w = &mut style.visuals.widgets;
            w.inactive.weak_bg_fill = Color32::TRANSPARENT;
            w.inactive.bg_fill = Color32::TRANSPARENT;
            w.inactive.bg_stroke = Stroke::NONE;
            w.inactive.fg_stroke = Stroke::new(1.0, pal.text);
            w.hovered.weak_bg_fill = pal.hover_bg;
            w.hovered.bg_fill = pal.hover_bg;
            w.hovered.bg_stroke = Stroke::NONE;
            w.hovered.fg_stroke = Stroke::new(1.0, pal.text);
            w.active.weak_bg_fill = pal.selected_bg;
            w.active.bg_fill = pal.selected_bg;
            w.active.bg_stroke = Stroke::NONE;
            w.active.fg_stroke = Stroke::new(1.0, pal.text);
        }
        let mut any = false;
        // Detected boards on ports.
        let mut seen = std::collections::HashSet::new();
        for port in &ports {
            let Some(fqbn) = port.fqbn.as_deref() else {
                continue;
            };
            let Some(board) = boards.iter().find(|b| b.fqbn == fqbn) else {
                continue;
            };
            if !seen.insert((board.fqbn.clone(), port.address.clone())) {
                continue;
            }
            any = true;
            let selected = current_board.as_deref() == Some(board.fqbn.as_str())
                && current_port.as_deref() == Some(port.address.as_str());
            let text = format!("{}   —   {}", board.name, port.address);
            let resp = ui.selectable_label(selected, RichText::new(text).font(semibold(13.5)));
            if resp.clicked() {
                ui.close();
                self.select_board_and_port(Some(board.clone()), Some(port.clone()), ctx);
                return;
            }
        }
        // Selected board connected on a port that is no longer auto-detected (or manual selection).
        if let (Some(board), Some(port)) = (&self.boards_config.board, &self.boards_config.port) {
            if !seen.contains(&(board.fqbn.clone(), port.address.clone())) {
                any = true;
                let text = format!("{}   —   {}", board.name, port.address);
                let resp = ui.selectable_label(true, RichText::new(text).font(semibold(13.5)));
                if resp.clicked() {
                    ui.close();
                }
            }
        }
        // Ports without a recognized board.
        for port in &ports {
            let known = port
                .fqbn
                .as_deref()
                .map(|f| boards.iter().any(|b| b.fqbn == f))
                .unwrap_or(false);
            if known {
                continue;
            }
            any = true;
            let selected = self
                .boards_config
                .port
                .as_ref()
                .map(|p| p.address == port.address)
                .unwrap_or(false)
                && self.boards_config.board.is_none();
            let label = format!("{}  (unknown board)", port.address);
            if ui
                .selectable_label(selected, RichText::new(label).font(semibold(13.5)))
                .clicked()
            {
                ui.close();
                self.select_board_and_port(
                    self.boards_config.board.clone(),
                    Some(port.clone()),
                    ctx,
                );
                return;
            }
        }
        if !any {
            ui.add_enabled(
                false,
                egui::Button::new(
                    RichText::new("No boards detected on any port").font(super::theme::font(13.0)),
                ),
            );
        }
        ui.separator();
        let footer = ui.add(
            egui::Button::new(
                RichText::new("Select other board and port...")
                    .font(semibold(13.5))
                    .color(pal.accent),
            )
            .frame(false),
        );
        if footer.clicked() {
            self.open_boards_config_dialog(ctx);
            ui.close();
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            ui.close();
        }
        let _ = Color32::TRANSPARENT;
    }
}

/// Helper trait to run UI code inside an explicit rectangle across egui versions.
trait AllocateAtRectCompat {
    fn allocate_ui_at_rect_compat<R>(
        &mut self,
        rect: egui::Rect,
        add: impl FnOnce(&mut Ui) -> R,
    ) -> R;
}

impl AllocateAtRectCompat for Ui {
    fn allocate_ui_at_rect_compat<R>(
        &mut self,
        rect: egui::Rect,
        add: impl FnOnce(&mut Ui) -> R,
    ) -> R {
        self.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
            ui.set_clip_rect(rect.intersect(ui.clip_rect()));
            add(ui)
        })
        .inner
    }
}
