//! Bottom dock: Output, Problems, Serial Monitor and Serial Plotter.

use super::icons::{paint_icon, Icon};
use super::state::*;
use super::theme::{font, mono, semibold, Palette};
use super::widgets::{chip, icon_button, icon_text_button, ButtonKind};
use super::ArduinoRideApp;
use crate::model::{Diagnostic, Severity};
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, CornerRadius, CursorIcon, Frame, Label, Layout,
    Margin, Rect, RichText, ScrollArea, Sense, Shape, Stroke, StrokeKind, TextEdit, Ui,
};

pub const BAUD_RATES: [u32; 17] = [
    300, 600, 1200, 2400, 4800, 9600, 14400, 19200, 28800, 38400, 57600, 74880, 115200, 230400,
    250000, 460800, 921600,
];

pub const LINE_ENDINGS: [&str; 4] = [
    "No Line Ending",
    "New Line",
    "Carriage Return",
    "Both NL & CR",
];

impl ArduinoRideApp {
    pub fn render_bottom(&mut self, ui: &mut Ui) {
        // egui 0.38 shrinks panels to their content unless the content claims
        // the full panel area, so reserve the whole resizable panel here.
        let full = ui.available_size();
        ui.set_min_size(full);
        let pal = self.palette.clone();
        let ctx = ui.ctx().clone();
        let rect = ui.max_rect();
        ui.painter()
            .rect_filled(rect, CornerRadius::ZERO, pal.panel_bg);
        ui.painter().line_segment(
            [rect.left_top(), rect.right_top()],
            Stroke::new(1.0, pal.border),
        );
        self.render_bottom_tabs(ui, &pal, &ctx);
        match self.output.tab {
            BottomTab::Output => self.render_output_tab(ui, &pal),
            BottomTab::Problems => self.render_problems_tab(ui, &pal),
            BottomTab::SerialMonitor => self.render_serial_monitor(ui, &pal, &ctx),
            BottomTab::SerialPlotter => self.render_serial_plotter(ui, &pal, &ctx),
        }
    }

    fn render_bottom_tabs(&mut self, ui: &mut Ui, pal: &Palette, ctx: &egui::Context) {
        let avail = ui.available_width();
        let (bar, _) = ui.allocate_exact_size(vec2(avail, 34.0), Sense::hover());
        let painter = ui.painter_at(bar);
        painter.rect_filled(bar, CornerRadius::ZERO, pal.panel_bg);
        painter.hline(
            bar.x_range(),
            bar.bottom() - 0.5,
            Stroke::new(1.0, pal.border),
        );

        let mut tabs: Vec<(BottomTab, String, Option<usize>, bool)> = Vec::new();
        tabs.push((BottomTab::Output, "Output".to_owned(), None, false));
        tabs.push((
            BottomTab::Problems,
            "Problems".to_owned(),
            Some(self.output.diagnostics.len()),
            false,
        ));
        if self.serial.monitor_requested {
            tabs.push((
                BottomTab::SerialMonitor,
                "Serial Monitor".to_owned(),
                None,
                true,
            ));
        }
        if self.serial.plotter_requested {
            tabs.push((
                BottomTab::SerialPlotter,
                "Serial Plotter".to_owned(),
                None,
                true,
            ));
        }

        let mut select: Option<BottomTab> = None;
        let mut close_serial: Option<BottomTab> = None;
        let mut hide_clicked = false;
        let mut clear_clicked = false;

        let mut x = bar.left() + 8.0;
        let active = self.output.tab;
        for (tab, label, badge, closable) in &tabs {
            let font_id = semibold(12.5);
            let galley = painter.layout_no_wrap(label.clone(), font_id.clone(), pal.text);
            let icon = match tab {
                BottomTab::Output => Icon::Terminal,
                BottomTab::Problems => Icon::Warning,
                BottomTab::SerialMonitor => Icon::Monitor,
                BottomTab::SerialPlotter => Icon::Plotter,
            };
            let badge_text = badge.map(|n| n.to_string());
            let badge_w = badge_text
                .as_ref()
                .map(|b| {
                    painter
                        .layout_no_wrap(b.clone(), semibold(10.5), pal.text)
                        .size()
                        .x
                        + 12.0
                })
                .unwrap_or(0.0);
            let w = 10.0
                + 16.0
                + 6.0
                + galley.size().x
                + if badge.is_some() { 6.0 + badge_w } else { 0.0 }
                + if *closable { 22.0 } else { 0.0 }
                + 10.0;
            let r = Rect::from_min_size(pos2(x, bar.top()), vec2(w, bar.height()));
            x += w;
            let is_active = *tab == active;
            let resp = ui.interact(
                r,
                egui::Id::unique(("bottom-tab", *tab as u8)),
                Sense::click(),
            );
            let tp = painter.with_clip_rect(r.intersect(bar));
            if is_active {
                tp.rect_filled(r, CornerRadius::ZERO, pal.bg);
                tp.rect_filled(
                    Rect::from_min_max(r.left_top(), pos2(r.right(), r.top() + 2.0)),
                    CornerRadius::ZERO,
                    pal.accent,
                );
            } else if resp.hovered() {
                tp.rect_filled(r, CornerRadius::ZERO, pal.hover_bg);
            }
            let fg = if is_active { pal.text } else { pal.text_muted };
            let mut tx = r.left() + 10.0;
            let icon_color = match tab {
                BottomTab::Problems if !self.output.diagnostics.is_empty() => {
                    if self.output.error_count() > 0 {
                        pal.error
                    } else {
                        pal.warning
                    }
                }
                BottomTab::SerialMonitor | BottomTab::SerialPlotter if self.serial.connected => {
                    pal.success
                }
                _ => {
                    if is_active {
                        pal.accent
                    } else {
                        pal.text_muted
                    }
                }
            };
            paint_icon(
                &tp,
                Rect::from_center_size(pos2(tx + 8.0, r.center().y), vec2(15.0, 15.0)),
                icon,
                icon_color,
                1.8,
            );
            tx += 22.0;
            tp.text(
                pos2(tx, r.center().y),
                Align2::LEFT_CENTER,
                label.clone(),
                font_id,
                fg,
            );
            tx += galley.size().x + 6.0;
            if let Some(b) = &badge_text {
                let badge_rect =
                    Rect::from_min_size(pos2(tx, r.center().y - 9.0), vec2(badge_w, 18.0));
                let (bg, bfg) = if *tab == BottomTab::Problems {
                    if self.output.error_count() > 0 {
                        (pal.error_bg, pal.error)
                    } else if self.output.warning_count() > 0 {
                        (pal.warning_bg, pal.warning)
                    } else {
                        (pal.hover_bg, pal.text_muted)
                    }
                } else {
                    (pal.hover_bg, pal.text_muted)
                };
                tp.rect_filled(badge_rect, CornerRadius::same(9), bg);
                tp.text(
                    badge_rect.center(),
                    Align2::CENTER_CENTER,
                    b.clone(),
                    semibold(10.5),
                    bfg,
                );
            }
            if *closable {
                let close_rect =
                    Rect::from_center_size(pos2(r.right() - 13.0, r.center().y), vec2(18.0, 18.0));
                let close_resp = ui.interact(
                    close_rect,
                    egui::Id::unique(("bottom-tab-close", *tab as u8)),
                    Sense::click(),
                );
                if close_resp.hovered() {
                    tp.rect_filled(close_rect, CornerRadius::same(4), pal.hover_bg);
                }
                paint_icon(
                    &tp,
                    Rect::from_center_size(close_rect.center(), vec2(10.0, 10.0)),
                    Icon::Close,
                    if close_resp.hovered() {
                        pal.text
                    } else {
                        pal.text_muted
                    },
                    2.0,
                );
                if close_resp.clicked() {
                    close_serial = Some(*tab);
                }
            }
            if resp.clicked() {
                select = Some(*tab);
            }
        }

        // Right-side controls
        let mut right_x = bar.right() - 8.0;
        // Collapse button
        let collapse_rect =
            Rect::from_center_size(pos2(right_x - 13.0, bar.center().y), vec2(26.0, 26.0));
        let collapse_resp = ui.interact(
            collapse_rect,
            egui::Id::unique("bottom-collapse"),
            Sense::click(),
        );
        if collapse_resp.hovered() {
            painter.rect_filled(collapse_rect, CornerRadius::same(4), pal.hover_bg);
        }
        paint_icon(
            &painter,
            Rect::from_center_size(collapse_rect.center(), vec2(15.0, 15.0)),
            Icon::ChevronDown,
            pal.text_muted,
            2.0,
        );
        if collapse_resp.on_hover_text("Hide panel").clicked() {
            hide_clicked = true;
        }
        right_x -= 34.0;

        if active == BottomTab::Output {
            let clear_rect =
                Rect::from_center_size(pos2(right_x - 13.0, bar.center().y), vec2(28.0, 28.0));
            let clear_resp =
                ui.interact(clear_rect, egui::Id::unique("output-clear"), Sense::click());
            if clear_resp.hovered() {
                painter.rect_filled(clear_rect, CornerRadius::same(4), pal.hover_bg);
            }
            paint_icon(
                &painter,
                Rect::from_center_size(clear_rect.center(), vec2(15.0, 15.0)),
                Icon::Clear,
                pal.text,
                1.8,
            );
            if clear_resp.on_hover_text("Clear Output").clicked() {
                clear_clicked = true;
            }
        }

        if let Some(tab) = select {
            self.output.tab = tab;
        }
        if let Some(tab) = close_serial {
            match tab {
                BottomTab::SerialMonitor => self.close_serial_tab(ctx, false),
                BottomTab::SerialPlotter => self.close_serial_tab(ctx, true),
                _ => {}
            }
        }
        if hide_clicked {
            // Hiding the dock also closes any serial widgets hosted in it so
            // the connection is not left running without a visible panel.
            if self.serial.monitor_requested {
                self.close_serial_tab(ctx, false);
            }
            if self.serial.plotter_requested {
                self.close_serial_tab(ctx, true);
            }
            self.output.visible = false;
        }
        if clear_clicked {
            self.output.text.clear();
            self.output.scroll_to_end = false;
        }
    }

    // ==================================================================
    // Output
    // ==================================================================

    fn render_output_tab(&mut self, ui: &mut Ui, pal: &Palette) {
        let rect = ui.available_rect_before_wrap();
        ui.painter()
            .rect_filled(rect, CornerRadius::ZERO, pal.output_bg);
        if let Some(label) = self.output.busy_label.clone() {
            Frame::NONE
                .fill(pal.output_bg)
                .inner_margin(Margin {
                    left: 12,
                    right: 12,
                    top: 6,
                    bottom: 2,
                })
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(
                            RichText::new(label)
                                .font(semibold(12.5))
                                .color(pal.output_fg),
                        );
                    });
                });
            let _ = rect;
        }
        if self.output.text.trim().is_empty() {
            if self.output.busy_label.is_none() {
                ui.add_space(18.0);
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new("Verify or upload a sketch to see compiler output here.")
                            .font(font(13.0))
                            .color(Color32::from_gray(130)),
                    );
                });
            }
            return;
        }
        let text = self.output.text.clone();
        ScrollArea::both()
            .id_salt("output-scroll")
            .auto_shrink([false, false])
            .stick_to_bottom(true)
            .show(ui, |ui| {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.add_space(8.0);
                    ui.add(
                        Label::new(RichText::new(&text).font(mono(12.5)).color(pal.output_fg))
                            .selectable(true)
                            .wrap_mode(egui::TextWrapMode::Extend),
                    );
                });
                ui.add_space(8.0);
            });
    }

    // ==================================================================
    // Problems
    // ==================================================================

    fn render_problems_tab(&mut self, ui: &mut Ui, pal: &Palette) {
        // Memory usage strip
        if !self.output.memory.is_empty() {
            Frame::NONE
                .fill(pal.panel_bg)
                .inner_margin(Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(14.0, 6.0);
                        for m in &self.output.memory {
                            let label = match m.name.as_str() {
                                "text" => "Flash",
                                "data" => "RAM",
                                other => other,
                            };
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!("{label}:"))
                                        .font(semibold(12.0))
                                        .color(pal.text_muted),
                                );
                                ui.label(
                                    RichText::new(format!(
                                        "{} / {} bytes ({:.1}%)",
                                        m.size,
                                        m.max_size,
                                        m.percent()
                                    ))
                                    .font(mono(12.0))
                                    .color(pal.text),
                                );
                                let (bar_rect, _) =
                                    ui.allocate_exact_size(vec2(90.0, 8.0), Sense::hover());
                                let p = ui.painter_at(bar_rect);
                                p.rect_filled(bar_rect, CornerRadius::same(4), pal.hover_bg);
                                let frac =
                                    (m.size as f32 / m.max_size.max(1) as f32).clamp(0.0, 1.0);
                                let fill = Rect::from_min_size(
                                    bar_rect.min,
                                    vec2(
                                        (bar_rect.width() * frac).max(if m.size > 0 {
                                            4.0
                                        } else {
                                            0.0
                                        }),
                                        bar_rect.height(),
                                    ),
                                );
                                let color = if frac > 0.9 {
                                    pal.error
                                } else if frac > 0.75 {
                                    pal.warning
                                } else {
                                    pal.accent
                                };
                                p.rect_filled(fill, CornerRadius::same(4), color);
                            });
                        }
                    });
                });
            let (sep, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
            ui.painter()
                .hline(sep.x_range(), sep.center().y, Stroke::new(1.0, pal.border));
        }

        if self.output.diagnostics.is_empty() {
            ui.add_space(18.0);
            ui.vertical_centered(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
                ui.painter().circle_filled(r.center(), 15.0, pal.success_bg);
                paint_icon(
                    ui.painter(),
                    Rect::from_center_size(r.center(), vec2(17.0, 17.0)),
                    Icon::Check,
                    pal.success,
                    2.0,
                );
                ui.add_space(6.0);
                ui.label(
                    RichText::new("No problems detected")
                        .font(semibold(13.0))
                        .color(pal.text),
                );
                ui.label(
                    RichText::new(
                        "Compiler errors and warnings will be listed here after a build.",
                    )
                    .font(font(12.0))
                    .color(pal.text_muted),
                );
            });
            return;
        }

        // Errors first, then warnings, then notes; preserve original order within groups.
        let mut diags: Vec<Diagnostic> = self.output.diagnostics.clone();
        diags.sort_by_key(|d| match d.severity {
            Severity::Error => 0,
            Severity::Warning => 1,
            Severity::Info => 2,
        });
        let mut clicked: Option<Diagnostic> = None;
        ScrollArea::vertical()
            .id_salt("problems-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                for d in &diags {
                    let (rect, resp) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::click());
                    let p = ui.painter_at(rect);
                    if resp.hovered() {
                        p.rect_filled(
                            rect.shrink2(vec2(6.0, 1.0)),
                            CornerRadius::same(4),
                            pal.hover_bg,
                        );
                    }
                    let (color, icon) = match d.severity {
                        Severity::Error => (pal.error, Icon::Error),
                        Severity::Warning => (pal.warning, Icon::Warning),
                        Severity::Info => (pal.info, Icon::Info),
                    };
                    paint_icon(
                        &p,
                        Rect::from_min_size(
                            pos2(rect.left() + 12.0, rect.top() + 12.0),
                            vec2(16.0, 16.0),
                        ),
                        icon,
                        color,
                        1.8,
                    );
                    p.text(
                        pos2(rect.left() + 36.0, rect.top() + 6.0),
                        Align2::LEFT_TOP,
                        truncate_str(d.title(), 140),
                        font(12.5),
                        pal.text,
                    );
                    let loc = d.location_label();
                    let meta = if loc.is_empty() {
                        d.severity.to_string()
                    } else {
                        format!("{loc}  ·  {}", d.severity)
                    };
                    p.text(
                        pos2(rect.left() + 36.0, rect.top() + 24.0),
                        Align2::LEFT_TOP,
                        meta,
                        mono(11.5),
                        pal.text_muted,
                    );
                    let resp = resp
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text(&d.message);
                    if resp.clicked() {
                        clicked = Some(d.clone());
                    }
                }
                ui.add_space(8.0);
            });
        if let Some(d) = clicked {
            self.reveal_diagnostic(&d);
        }
    }

    // ==================================================================
    // Serial Monitor / Plotter shared toolbar pieces
    // ==================================================================

    fn serial_status_dot(&self, ui: &mut Ui, pal: &Palette, x: f32, cy: f32) {
        let color = if self.serial.connected {
            pal.success
        } else if self.serial.status.starts_with("Error")
            || self.serial.status.contains("Could not")
        {
            pal.error
        } else {
            pal.text_faint
        };
        let p = ui.painter();
        p.circle_filled(pos2(x, cy), 4.0, color);
    }

    fn apply_serial_control_changes(&mut self, ctx: &egui::Context) {
        self.serialize_controls_to_settings();
        self.sync_serial(ctx);
    }

    fn serialize_controls_to_settings(&mut self) {
        self.settings.serial_baud = self.serial.baud;
        self.settings.serial_autoscroll = self.serial.auto_scroll;
        self.settings.serial_timestamp = self.serial.timestamp;
        self.persist_settings();
    }

    fn baud_combo(&mut self, ui: &mut Ui, pal: &Palette) -> bool {
        let mut changed = false;
        let mut selected = self.serial.baud;
        egui::ComboBox::from_id_salt("serial-baud")
            .width(92.0)
            .selected_text(RichText::new(format!("{selected} baud")).font(semibold(12.0)))
            .show_ui(ui, |ui| {
                ui.set_min_width(110.0);
                for b in BAUD_RATES {
                    if ui
                        .selectable_label(selected == b, format!("{b} baud"))
                        .clicked()
                    {
                        selected = b;
                    }
                }
            });
        if selected != self.serial.baud {
            self.serial.baud = selected;
            self.settings.serial_baud = selected;
            changed = true;
        }
        let _ = pal;
        changed
    }

    // ==================================================================
    // Serial Monitor
    // ==================================================================

    fn render_serial_monitor(&mut self, ui: &mut Ui, pal: &Palette, ctx: &egui::Context) {
        let mut controls_changed = false;
        // ---- Toolbar row -------------------------------------------------
        Frame::NONE
            .fill(pal.panel_bg)
            .inner_margin(Margin::symmetric(10, 4))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let (dot_rect, _) = ui.allocate_exact_size(vec2(10.0, 20.0), Sense::hover());
                    self.serial_status_dot(ui, pal, dot_rect.center().x, dot_rect.center().y);
                    let status = if self.serial.connected {
                        format!(
                            "Connected to {}",
                            self.serial.port_address.clone().unwrap_or_default()
                        )
                    } else if self.serial.status.is_empty() {
                        "Not connected".to_owned()
                    } else {
                        self.serial.status.clone()
                    };
                    ui.add(
                        Label::new(
                            RichText::new(truncate_str(&status, 44))
                                .font(semibold(12.0))
                                .color(pal.text),
                        )
                        .truncate(),
                    );
                    if self.baud_combo(ui, pal) {
                        controls_changed = true;
                    }
                    // Line ending dropdown
                    let mut ending = self.settings.serial_line_ending.clone();
                    let before = ending.clone();
                    egui::ComboBox::from_id_salt("serial-line-ending")
                        .width(126.0)
                        .selected_text(RichText::new(ending.clone()).font(semibold(12.0)))
                        .show_ui(ui, |ui| {
                            ui.set_min_width(150.0);
                            for opt in LINE_ENDINGS {
                                if ui.selectable_label(ending == opt, opt).clicked() {
                                    ending = opt.to_owned();
                                }
                            }
                        });
                    if ending != before {
                        self.settings.serial_line_ending = ending;
                        self.persist_settings();
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        if icon_button(ui, pal, Icon::Copy, "Copy output", true, 26.0).clicked() {
                            ctx.copy_text(self.serial.lines.join("\n"));
                        }
                        if icon_button(ui, pal, Icon::Clear, "Clear output", true, 26.0).clicked() {
                            self.serial.lines.clear();
                        }
                        if chip(ui, pal, "Timestamp", self.serial.timestamp)
                            .on_hover_text("Show timestamps")
                            .clicked()
                        {
                            self.serial.timestamp = !self.serial.timestamp;
                            controls_changed = true;
                        }
                        if chip(ui, pal, "Autoscroll", self.serial.auto_scroll)
                            .on_hover_text("Autoscroll output")
                            .clicked()
                        {
                            self.serial.auto_scroll = !self.serial.auto_scroll;
                            controls_changed = true;
                        }
                    });
                });
            });
        let (sep, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
        ui.painter()
            .hline(sep.x_range(), sep.center().y, Stroke::new(1.0, pal.border));

        // ---- Input row height --------------------------------------------
        let input_h = 38.0;
        let output_rect = Rect::from_min_max(
            ui.cursor().min,
            pos2(
                ui.max_rect().right(),
                (ui.max_rect().bottom() - input_h).max(ui.cursor().min.y),
            ),
        );

        // ---- Output area --------------------------------------------------
        let mut oui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(output_rect)
                .layout(Layout::top_down(Align::LEFT)),
        );
        oui.set_clip_rect(output_rect.intersect(ui.clip_rect()));
        let p = oui.painter_at(output_rect);
        p.rect_filled(output_rect, CornerRadius::ZERO, pal.output_bg);
        if self.serial.lines.is_empty() {
            oui.vertical_centered(|ui| {
                ui.add_space((output_rect.height() * 0.28).max(8.0));
                ui.label(
                    RichText::new("Messages printed by your board using Serial will appear here.")
                        .font(font(13.0))
                        .color(Color32::from_gray(140)),
                );
                ui.add_space(2.0);
                ui.label(
                    RichText::new(
                        "Tip: call Serial.begin(baud) in setup() and Serial.println() in loop().",
                    )
                    .font(font(12.0))
                    .color(Color32::from_gray(105)),
                );
            });
        } else {
            let row_h = 17.0;
            let lines_len = self.serial.lines.len();
            ScrollArea::vertical()
                .id_salt("serial-monitor-scroll")
                .auto_shrink([false, false])
                .stick_to_bottom(self.serial.auto_scroll)
                .show_rows(&mut oui, row_h, lines_len, |ui, range| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for i in range {
                        if let Some(line) = self.serial.lines.get(i) {
                            ui.add(
                                Label::new(
                                    RichText::new(line).font(mono(12.5)).color(pal.output_fg),
                                )
                                .selectable(true)
                                .wrap_mode(egui::TextWrapMode::Extend),
                            );
                        }
                    }
                });
        }
        // Reserve the output region in the parent UI.
        ui.allocate_rect(output_rect, Sense::hover());

        // ---- Input row -----------------------------------------------------
        if self.serial.focus_input {
            ctx.memory_mut(|m| m.request_focus(egui::Id::unique("serial-input")));
            self.serial.focus_input = false;
        }
        let input_rect = Rect::from_min_max(
            pos2(ui.max_rect().left(), output_rect.bottom()),
            ui.max_rect().right_bottom(),
        );
        let mut iui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(input_rect.shrink2(vec2(8.0, 5.0)))
                .layout(Layout::left_to_right(Align::Center)),
        );
        iui.set_clip_rect(input_rect.intersect(ui.clip_rect()));
        let send_w = 78.0;
        let edit_w = (input_rect.width() - 16.0 - send_w - 8.0).max(60.0);
        let edit_resp = iui.add(
            TextEdit::singleline(&mut self.serial.input)
                .id(egui::Id::unique("serial-input"))
                .hint_text(
                    RichText::new("Message (Enter to send)")
                        .font(font(12.5))
                        .color(pal.text_faint),
                )
                .font(mono(12.5))
                .text_color(pal.text)
                .frame(egui::Frame::NONE)
                .margin(Margin::symmetric(8, 5))
                .background_color(pal.input_bg)
                .desired_width(edit_w),
        );
        let enter_pressed = edit_resp.has_focus() && iui.input(|i| i.key_pressed(egui::Key::Enter));
        let mut send_clicked = false;
        if icon_text_button(
            &mut iui,
            pal,
            Icon::Send,
            "Send",
            ButtonKind::Primary,
            self.serial.connected,
            70.0,
        )
        .clicked()
        {
            send_clicked = true;
        }
        if (enter_pressed || send_clicked) && self.serial.connected {
            self.send_serial(ctx);
        }

        if controls_changed {
            self.apply_serial_control_changes(ctx);
        }
    }

    // ==================================================================
    // Serial Plotter
    // ==================================================================

    fn render_serial_plotter(&mut self, ui: &mut Ui, pal: &Palette, ctx: &egui::Context) {
        let mut controls_changed = false;
        let mut clear_clicked = false;
        let mut pause_toggled = false;
        Frame::NONE
            .fill(pal.panel_bg)
            .inner_margin(Margin::symmetric(10, 4))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let (dot_rect, _) = ui.allocate_exact_size(vec2(10.0, 20.0), Sense::hover());
                    self.serial_status_dot(ui, pal, dot_rect.center().x, dot_rect.center().y);
                    let status = if self.serial.connected {
                        format!(
                            "Connected to {}",
                            self.serial.port_address.clone().unwrap_or_default()
                        )
                    } else if self.serial.status.is_empty() {
                        "Not connected".to_owned()
                    } else {
                        self.serial.status.clone()
                    };
                    ui.add(
                        Label::new(
                            RichText::new(truncate_str(&status, 44))
                                .font(semibold(12.0))
                                .color(pal.text),
                        )
                        .truncate(),
                    );
                    if self.baud_combo(ui, pal) {
                        controls_changed = true;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        if icon_button(ui, pal, Icon::Clear, "Clear plot", true, 26.0).clicked() {
                            clear_clicked = true;
                        }
                        let (icon, tip) = if self.serial.plot_paused {
                            (Icon::Play, "Resume plotting")
                        } else {
                            (Icon::Pause, "Pause plotting")
                        };
                        if icon_button(ui, pal, icon, tip, true, 26.0).clicked() {
                            pause_toggled = true;
                        }
                        if chip(ui, pal, "Paused", self.serial.plot_paused).clicked() {
                            pause_toggled = true;
                        }
                    });
                });
            });
        let (sep, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
        ui.painter()
            .hline(sep.x_range(), sep.center().y, Stroke::new(1.0, pal.border));

        if clear_clicked {
            self.serial.plot_samples.clear();
        }
        if pause_toggled {
            self.serial.plot_paused = !self.serial.plot_paused;
        }
        if controls_changed {
            self.apply_serial_control_changes(ctx);
        }

        // ---- Plot area -----------------------------------------------------
        let rect = ui.available_rect_before_wrap();
        if rect.width() < 40.0 || rect.height() < 40.0 {
            return;
        }
        let _ = ui.allocate_rect(rect, Sense::hover());
        let painter = ui.painter_at(rect);
        let bg = if pal.dark {
            Color32::from_rgb(0x0b, 0x12, 0x14)
        } else {
            Color32::from_rgb(0xff, 0xff, 0xff)
        };
        painter.rect_filled(rect, CornerRadius::ZERO, bg);

        let samples = &self.serial.plot_samples;
        let channels = self
            .serial
            .plot_names
            .len()
            .max(samples.first().map(|s| s.len()).unwrap_or(0));
        if samples.is_empty() || channels == 0 {
            let mut pui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(rect)
                    .layout(Layout::top_down(Align::Center)),
            );
            pui.set_clip_rect(rect.intersect(ui.clip_rect()));
            pui.add_space((rect.height() * 0.3).max(8.0));
            pui.label(
                RichText::new("Waiting for numeric data from your board...")
                    .font(semibold(14.0))
                    .color(pal.text_muted),
            );
            pui.add_space(3.0);
            pui.label(
                RichText::new("Try printing values with Serial.println(analogRead(A0)); or separated values like \"1, 2, 3\".")
                    .font(font(12.5))
                    .color(pal.text_faint),
            );
            return;
        }

        // Compute min/max.
        let mut min_v = f64::INFINITY;
        let mut max_v = f64::NEG_INFINITY;
        for s in samples {
            for &v in s {
                if v.is_finite() {
                    min_v = min_v.min(v);
                    max_v = max_v.max(v);
                }
            }
        }
        if !min_v.is_finite() || !max_v.is_finite() {
            return;
        }
        if (max_v - min_v).abs() < f64::EPSILON {
            let pad = if min_v.abs() < 1.0 {
                1.0
            } else {
                min_v.abs() * 0.1
            };
            min_v -= pad;
            max_v += pad;
        } else {
            let pad = (max_v - min_v) * 0.08;
            min_v -= pad;
            max_v += pad;
        }

        let legend_h = 26.0;
        let plot = Rect::from_min_max(
            pos2(rect.left() + 58.0, rect.top() + legend_h + 6.0),
            pos2(rect.right() - 14.0, rect.bottom() - 34.0),
        );
        if plot.width() < 20.0 || plot.height() < 20.0 {
            return;
        }

        // Grid + y-axis labels.
        let grid_color = if pal.dark {
            Color32::from_rgba_unmultiplied(0xda, 0xe3, 0xe3, 24)
        } else {
            Color32::from_rgba_unmultiplied(0x4e, 0x5b, 0x61, 26)
        };
        let axis_text = if pal.dark {
            Color32::from_gray(150)
        } else {
            Color32::from_gray(110)
        };
        let steps_y = 4usize;
        for i in 0..=steps_y {
            let t = i as f32 / steps_y as f32;
            let y = plot.bottom() - t * plot.height();
            painter.line_segment(
                [pos2(plot.left(), y), pos2(plot.right(), y)],
                Stroke::new(1.0, grid_color),
            );
            let val = min_v + (max_v - min_v) * t as f64;
            painter.text(
                pos2(plot.left() - 8.0, y),
                Align2::RIGHT_CENTER,
                format_value(val),
                mono(10.5),
                axis_text,
            );
        }
        let steps_x = 8usize;
        for i in 0..=steps_x {
            let t = i as f32 / steps_x as f32;
            let x = plot.left() + t * plot.width();
            painter.line_segment(
                [pos2(x, plot.top()), pos2(x, plot.bottom())],
                Stroke::new(1.0, grid_color),
            );
        }
        // Axes border
        painter.rect_stroke(
            plot,
            CornerRadius::ZERO,
            Stroke::new(1.0, palette_border(pal)),
            StrokeKind::Inside,
        );

        // Legend
        let mut lx = rect.left() + 14.0;
        for ch in 0..channels {
            let color = pal.plot_colors[ch % pal.plot_colors.len()];
            painter.circle_filled(pos2(lx + 5.0, rect.top() + 13.0), 4.5, color);
            let name = self
                .serial
                .plot_names
                .get(ch)
                .cloned()
                .unwrap_or_else(|| format!("Channel {}", ch + 1));
            let latest = samples
                .last()
                .and_then(|s| s.get(ch))
                .map(|v| format!(" = {}", format_value(*v)))
                .unwrap_or_default();
            let text = format!("{name}{latest}");
            let galley = painter.layout_no_wrap(text, semibold(11.5), pal.text);
            painter.galley(
                pos2(lx + 14.0, rect.top() + 13.0 - galley.size().y / 2.0),
                galley.clone(),
                pal.text,
            );
            lx += 30.0 + galley.size().x + 10.0;
            if lx > rect.right() - 40.0 {
                break;
            }
        }

        // Polylines
        let n = samples.len();
        let x_for = |i: usize| -> f32 {
            if n <= 1 {
                plot.right()
            } else {
                plot.left() + (i as f32 / (n - 1) as f32) * plot.width()
            }
        };
        let y_for = |v: f64| -> f32 {
            let t = ((v - min_v) / (max_v - min_v)).clamp(0.0, 1.0) as f32;
            plot.bottom() - t * plot.height()
        };
        for ch in 0..channels {
            let color = pal.plot_colors[ch % pal.plot_colors.len()];
            let mut points: Vec<egui::Pos2> = Vec::with_capacity(n);
            for (i, sample) in samples.iter().enumerate() {
                if let Some(&v) = sample.get(ch) {
                    if v.is_finite() {
                        points.push(pos2(x_for(i), y_for(v)));
                    }
                }
            }
            if points.len() == 1 {
                painter.circle_filled(points[0], 3.5, color);
            } else if points.len() > 1 {
                painter.add(Shape::line(points.clone(), Stroke::new(1.8, color)));
                if let Some(last) = points.last() {
                    painter.circle_filled(*last, 3.0, color);
                }
            }
        }
        // Footer info
        painter.text(
            pos2(rect.left() + 14.0, rect.bottom() - 9.0),
            Align2::LEFT_BOTTOM,
            format!("{n} sample{}", if n == 1 { "" } else { "s" }),
            mono(10.5),
            axis_text,
        );
        painter.text(
            pos2(rect.right() - 14.0, rect.bottom() - 9.0),
            Align2::RIGHT_BOTTOM,
            if self.serial.plot_paused {
                "Paused"
            } else {
                "Live"
            },
            semibold(10.5),
            if self.serial.plot_paused {
                pal.warning
            } else {
                pal.success
            },
        );
    }
}

fn palette_border(pal: &Palette) -> Color32 {
    if pal.dark {
        Color32::from_rgba_unmultiplied(0xda, 0xe3, 0xe3, 60)
    } else {
        Color32::from_rgba_unmultiplied(0x4e, 0x5b, 0x61, 60)
    }
}

fn format_value(v: f64) -> String {
    if !v.is_finite() {
        return "—".to_owned();
    }
    let abs = v.abs();
    if abs >= 100_000.0 || (abs > 0.0 && abs < 0.001) {
        format!("{v:.2e}")
    } else if (v - v.round()).abs() < 0.0001 {
        format!("{}", v.round() as i64)
    } else if abs >= 1000.0 {
        format!("{v:.0}")
    } else if abs >= 10.0 {
        format!("{v:.1}")
    } else {
        format!("{v:.2}")
    }
}

fn truncate_str(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_owned()
    } else {
        let mut s: String = text.chars().take(max.saturating_sub(1)).collect();
        s.push('…');
        s
    }
}
