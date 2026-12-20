//! Modal dialogs (Preferences, Boards Config, About, Input, Confirm, Unsaved)
//! and toast notifications.

use super::bottom::{BAUD_RATES, LINE_ENDINGS};
use super::controller::apply_details_to_draft;
use super::icons::{paint_arduino_logo, paint_icon, Icon};
use super::state::*;
use super::theme::{bold, font, semibold, Palette};
use super::widgets::{icon_button, icon_text_button, ButtonKind, InputKind};
use super::ArduinoRideApp;
use crate::migrate::MigrationPlan;
use crate::model::{Board, BoardsConfig, Port};
use crate::settings::{Settings, ThemeMode};
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, CornerRadius, Frame, Id, Layout, Margin, Modal,
    RichText, ScrollArea, Sense, Stroke, TextEdit, Ui,
};
use std::collections::BTreeMap;

enum DialogResult {
    Close,
    ApplyPreferences(Settings),
    BoardsConfirm(BoardsConfig),
    InputConfirm {
        value: String,
        purpose: InputPurpose,
    },
    Confirm(ConfirmAction),
    UnsavedSave,
    UnsavedDiscard,
    ApplySetup(MigrationPlan, bool),
    SkipSetup,
}

impl ArduinoRideApp {
    pub fn render_dialogs(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.dialog.take() else {
            return;
        };
        let pal = self.palette.clone();
        let mut result: Option<DialogResult> = None;

        let modal =
            Modal::new(Id::unique("arduino-ride-dialog")).show(ctx, |ui| match &mut dialog {
                Dialog::Preferences {
                    draft,
                    urls_text,
                    error,
                } => {
                    if let Some(r) = self.dialog_preferences(ui, &pal, draft, urls_text, error, ctx)
                    {
                        result = Some(r);
                    }
                }
                Dialog::BoardsConfig {
                    draft,
                    details,
                    loading_details,
                    error,
                } => {
                    if let Some(r) = self.dialog_boards_config(
                        ui,
                        &pal,
                        draft,
                        details,
                        loading_details,
                        error,
                        ctx,
                    ) {
                        result = Some(r);
                    }
                }
                Dialog::About => {
                    if let Some(r) = self.dialog_about(ui, &pal) {
                        result = Some(r);
                    }
                }
                Dialog::Input {
                    title,
                    label,
                    value,
                    purpose,
                    error,
                    focus,
                } => {
                    if let Some(r) =
                        dialog_input(ui, &pal, title, label, value, purpose, error, focus)
                    {
                        result = Some(r);
                    }
                }
                Dialog::Confirm {
                    title,
                    message,
                    confirm_label,
                    danger,
                    action,
                } => {
                    if let Some(r) =
                        dialog_confirm(ui, &pal, title, message, confirm_label, *danger, action)
                    {
                        result = Some(r);
                    }
                }
                Dialog::Unsaved { .. } => {
                    let name = self
                        .sketch
                        .as_ref()
                        .map(|s| s.name.clone())
                        .unwrap_or_else(|| "this sketch".to_owned());
                    if let Some(r) = dialog_unsaved(ui, &pal, &name) {
                        result = Some(r);
                    }
                }
                Dialog::Setup {
                    plan,
                    keep_both,
                    error,
                } => {
                    if let Some(r) = dialog_setup(ui, &pal, plan, keep_both, error) {
                        result = Some(r);
                    }
                }
            });

        let dismissed = modal.should_close() || modal.backdrop_response.clicked();
        let had_result = result.is_some();
        let mut keep_open = false;
        match result {
            Some(DialogResult::Close) => {}
            Some(DialogResult::ApplyPreferences(new_settings)) => {
                self.apply_preferences(ctx, new_settings);
            }
            Some(DialogResult::BoardsConfirm(config)) => {
                self.confirm_boards_config(config, ctx);
            }
            Some(DialogResult::InputConfirm { value, purpose }) => match purpose {
                InputPurpose::RenameFile(path) => {
                    self.rename_file(&path, value.trim());
                }
                InputPurpose::SaveAsName(_) | InputPurpose::Message(_) => {}
            },
            Some(DialogResult::Confirm(action)) => match action {
                ConfirmAction::DeleteSketch(path) => self.delete_sketch(&path),
                ConfirmAction::OverwriteAddFile { src } => self.copy_file_into_sketch(&src, true),
                ConfirmAction::DeleteFile(path) => self.delete_file(&path),
                ConfirmAction::Quit => self.perform_action(PendingAction::Quit, ctx),
            },
            Some(DialogResult::UnsavedSave) => {
                let pending = match &dialog {
                    Dialog::Unsaved { action } => action.clone(),
                    _ => PendingAction::None,
                };
                let saved = self.save_for_unsaved(ctx);
                if saved {
                    self.perform_action(pending, ctx);
                } else {
                    // Save As was cancelled or saving failed: keep the prompt.
                    keep_open = true;
                }
            }
            Some(DialogResult::UnsavedDiscard) => {
                let pending = match &dialog {
                    Dialog::Unsaved { action } => action.clone(),
                    _ => PendingAction::None,
                };
                self.perform_action(pending, ctx);
            }
            Some(DialogResult::ApplySetup(plan, keep_both)) => {
                self.settings.import_prompt_done = true;
                match self.apply_import_plan(&plan, ctx) {
                    Ok(()) => {
                        let summary = format!(
                            "{} settings, {} libraries, {} cores, {} sketches{}",
                            plan.prefs.value_count(),
                            plan.total_libraries(),
                            plan.installed_cores,
                            plan.sketches,
                            if plan.recent_sketches > 0 {
                                format!(", {} recent", plan.recent_sketches)
                            } else {
                                String::new()
                            }
                        );
                        self.notify_success("Arduino IDE setup imported", Some(summary));
                        if !keep_both {
                            if let Some(install) = plan.original_install.clone() {
                                self.start_uninstall_original(install, ctx);
                            }
                        }
                    }
                    Err(e) => {
                        self.notify_error("Import finished with an error", Some(e));
                    }
                }
                self.persist_settings();
            }
            Some(DialogResult::SkipSetup) => {
                self.settings.import_prompt_done = true;
                self.persist_settings();
            }
            None => {}
        }

        // Keep the dialog open until the user explicitly confirms or cancels
        // (Esc / backdrop click / window close all count as cancel).
        if keep_open || (!had_result && !dismissed) {
            self.dialog = Some(dialog);
        } else if !had_result && matches!(&dialog, Dialog::Setup { .. }) {
            // Dismissing the setup wizard counts as "skip for now" so it does
            // not reappear on every launch.
            self.settings.import_prompt_done = true;
            self.persist_settings();
        }
    }

    fn save_for_unsaved(&mut self, ctx: &egui::Context) -> bool {
        if self
            .sketch
            .as_ref()
            .map(|s| s.is_temporary)
            .unwrap_or(false)
        {
            self.save_as(ctx)
        } else {
            self.save_all_dirty()
        }
    }

    fn confirm_boards_config(&mut self, config: BoardsConfig, ctx: &egui::Context) {
        let prev_port = self.boards_config.port.as_ref().map(|p| p.address.clone());
        self.boards_config = config;
        if let Some(fqbn) = self.boards_config.fqbn().map(str::to_owned) {
            self.request_board_details(&fqbn, ctx);
            self.apply_option_defaults(&fqbn);
        }
        self.save_board_settings();
        let new_port = self.boards_config.port.as_ref().map(|p| p.address.clone());
        if prev_port != new_port && (self.serial.monitor_requested || self.serial.plotter_requested)
        {
            self.sync_serial(ctx);
        }
    }

    // ==================================================================
    // Preferences
    // ==================================================================

    fn dialog_preferences(
        &mut self,
        ui: &mut Ui,
        pal: &Palette,
        draft: &mut Settings,
        urls_text: &mut String,
        error: &mut Option<String>,
        ctx: &egui::Context,
    ) -> Option<DialogResult> {
        ui.set_width(640.0);
        ui.label(
            RichText::new("Preferences")
                .font(bold(20.0))
                .color(pal.text),
        );
        ui.add_space(2.0);
        ui.label(
            RichText::new("Changes are applied when you press OK.")
                .font(font(12.0))
                .color(pal.text_muted),
        );
        ui.add_space(10.0);
        if let Some(err) = error.as_ref() {
            Frame::NONE
                .fill(pal.error_bg)
                .corner_radius(CornerRadius::same(6))
                .inner_margin(Margin::symmetric(10, 7))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(err).font(font(12.5)).color(pal.error));
                });
            ui.add_space(8.0);
        }

        let mut picked_sketchbook: Option<String> = None;
        let mut picked_cli: Option<String> = None;
        let mut reset_defaults = false;
        let mut close: Option<DialogResult> = None;

        ScrollArea::vertical()
            .id_salt("preferences-scroll")
            .max_height((ctx.content_rect().height() - 240.0).clamp(260.0, 560.0))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width(ui.available_width() - 8.0);

                // ---------- General ------------------------------------------
                section_title(ui, pal, "General");
                pref_row(ui, pal, "Theme", |ui| {
                    let mut selected = draft.theme;
                    egui::ComboBox::from_id_salt("pref-theme")
                        .width(180.0)
                        .selected_text(selected.label())
                        .show_ui(ui, |ui| {
                            for mode in [ThemeMode::System, ThemeMode::Light, ThemeMode::Dark] {
                                if ui.selectable_label(selected == mode, mode.label()).clicked() {
                                    selected = mode;
                                }
                            }
                        });
                    draft.theme = selected;
                });
                pref_row(ui, pal, "Interface scale", |ui| {
                    ui.add(
                        egui::Slider::new(&mut draft.interface_scale, 75.0..=150.0)
                            .step_by(5.0)
                            .suffix("%"),
                    );
                });
                pref_row(ui, pal, "Editor font size", |ui| {
                    ui.add(
                        egui::Slider::new(&mut draft.editor_font_size, 9.0..=32.0)
                            .step_by(1.0)
                            .suffix(" px"),
                    );
                });
                pref_row(ui, pal, "Editor", |ui| {
                    ui.checkbox(&mut draft.line_numbers, "Show line numbers");
                });
                pref_row(ui, pal, "Sketchbook location", |ui| {
                    ui.horizontal(|ui| {
                        ui.add(
                            TextEdit::singleline(&mut draft.sketchbook_dir)
                                .desired_width(330.0)
                                .text_color(pal.text)
                                .background_color(pal.input_bg),
                        );
                        if ui.button("Browse...").clicked() {
                            if let Some(dir) = rfd::FileDialog::new()
                                .set_title("Choose Sketchbook Folder")
                                .set_directory(if draft.sketchbook_dir.trim().is_empty() {
                                    crate::settings::default_sketchbook_dir()
                                } else {
                                    std::path::PathBuf::from(draft.sketchbook_dir.trim())
                                })
                                .pick_folder()
                            {
                                picked_sketchbook = Some(dir.to_string_lossy().into_owned());
                            }
                        }
                    });
                });
                pref_row(ui, pal, "Sketchbook", |ui| {
                    ui.checkbox(
                        &mut draft.sketchbook_show_all_files,
                        "Show all files inside sketches",
                    );
                });

                ui.add_space(8.0);
                // ---------- Compiler -----------------------------------------
                section_title(ui, pal, "Compiler");
                pref_row(ui, pal, "Build", |ui| {
                    ui.checkbox(&mut draft.compile_verbose, "Show verbose output during compile");
                });
                pref_row(ui, pal, "Warnings", |ui| {
                    let mut selected = draft.compile_warnings.clone();
                    let before = selected.clone();
                    egui::ComboBox::from_id_salt("pref-warnings")
                        .width(180.0)
                        .selected_text(selected.clone())
                        .show_ui(ui, |ui| {
                            for w in ["None", "Default", "More", "All"] {
                                if ui.selectable_label(selected == w, w).clicked() {
                                    selected = w.to_owned();
                                }
                            }
                        });
                    if selected != before {
                        draft.compile_warnings = selected;
                    }
                });
                pref_row(ui, pal, "Before building", |ui| {
                    ui.checkbox(
                        &mut draft.auto_save_before_verify,
                        "Write editor changes to disk before verify/upload",
                    );
                });

                ui.add_space(8.0);
                // ---------- Upload -------------------------------------------
                section_title(ui, pal, "Upload");
                pref_row(ui, pal, "Upload", |ui| {
                    ui.checkbox(&mut draft.upload_verbose, "Show verbose output during upload");
                });
                pref_row(ui, pal, "Verification", |ui| {
                    ui.vertical(|ui| {
                        ui.checkbox(
                            &mut draft.upload_auto_verify,
                            "Verify code before uploading (auto-verify)",
                        );
                        ui.checkbox(
                            &mut draft.upload_verify,
                            "Verify uploaded binary matches the board memory",
                        );
                    });
                });

                ui.add_space(8.0);
                // ---------- Serial Monitor -----------------------------------
                section_title(ui, pal, "Serial Monitor & Plotter");
                pref_row(ui, pal, "Baud rate", |ui| {
                    let mut selected = draft.serial_baud;
                    egui::ComboBox::from_id_salt("pref-baud")
                        .width(180.0)
                        .selected_text(format!("{selected} baud"))
                        .show_ui(ui, |ui| {
                            for b in BAUD_RATES {
                                if ui.selectable_label(selected == b, format!("{b} baud")).clicked() {
                                    selected = b;
                                }
                            }
                        });
                    draft.serial_baud = selected;
                });
                pref_row(ui, pal, "Line ending", |ui| {
                    let mut selected = draft.serial_line_ending.clone();
                    let before = selected.clone();
                    egui::ComboBox::from_id_salt("pref-line-ending")
                        .width(180.0)
                        .selected_text(selected.clone())
                        .show_ui(ui, |ui| {
                            for opt in LINE_ENDINGS {
                                if ui.selectable_label(selected == opt, opt).clicked() {
                                    selected = opt.to_owned();
                                }
                            }
                        });
                    if selected != before {
                        draft.serial_line_ending = selected;
                    }
                });
                pref_row(ui, pal, "Options", |ui| {
                    ui.vertical(|ui| {
                        ui.checkbox(&mut draft.serial_autoscroll, "Autoscroll serial output");
                        ui.checkbox(&mut draft.serial_timestamp, "Show timestamps");
                    });
                });
                pref_row(ui, pal, "Plotter samples", |ui| {
                    ui.add(egui::Slider::new(&mut draft.plotter_samples, 50..=2000).step_by(50.0));
                });

                ui.add_space(8.0);
                // ---------- Arduino CLI --------------------------------------
                section_title(ui, pal, "Arduino CLI");
                pref_row(ui, pal, "CLI path", |ui| {
                    ui.horizontal(|ui| {
                        ui.add(
                            TextEdit::singleline(&mut draft.cli_path)
                                .hint_text("Auto-detect")
                                .desired_width(330.0)
                                .text_color(pal.text)
                                .background_color(pal.input_bg),
                        );
                        if ui.button("Browse...").clicked() {
                            if let Some(file) = rfd::FileDialog::new()
                                .set_title("Locate arduino-cli")
                                .pick_file()
                            {
                                picked_cli = Some(file.to_string_lossy().into_owned());
                            }
                        }
                    });
                });
                pref_row(ui, pal, "CLI status", |ui| {
                    match (&self.cli_version, &self.cli_error) {
                        (Some(v), None) => {
                            ui.label(
                                RichText::new(format!("arduino-cli {v} is ready"))
                                    .font(semibold(12.5))
                                    .color(pal.success),
                            );
                        }
                        (_, Some(err)) => {
                            ui.label(RichText::new(err.clone()).font(font(12.5)).color(pal.error));
                        }
                        _ => {
                            ui.label(RichText::new("Not detected").font(font(12.5)).color(pal.text_muted));
                        }
                    }
                });
                pref_row(ui, pal, "Additional Boards Manager URLs", |ui| {
                    ui.add(
                        TextEdit::multiline(urls_text)
                            .desired_rows(3)
                            .desired_width(400.0)
                            .hint_text("https://example.com/package_index.json (one per line)")
                            .text_color(pal.text)
                            .background_color(pal.input_bg),
                    );
                });
                pref_row(ui, pal, "Updates", |ui| {
                    ui.checkbox(&mut draft.check_for_updates, "Check for updates (shown as notifications)");
                });

                ui.add_space(8.0);
                ui.label(
                    RichText::new(
                        "Arduino CLI uses its own configuration file managed by Arduino Ride. Existing sketches and libraries in your default Arduino folder are reused.",
                    )
                    .font(font(11.5))
                    .color(pal.text_faint),
                );
            });

        if let Some(dir) = picked_sketchbook {
            draft.sketchbook_dir = dir;
        }
        if let Some(file) = picked_cli {
            draft.cli_path = file;
        }

        ui.add_space(12.0);
        ui.separator();
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if icon_text_button(
                ui,
                pal,
                Icon::Refresh,
                "Restore Defaults",
                ButtonKind::Ghost,
                true,
                0.0,
            )
            .clicked()
            {
                reset_defaults = true;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if icon_text_button(ui, pal, Icon::Check, "OK", ButtonKind::Primary, true, 84.0)
                    .clicked()
                {
                    close = Some(DialogResult::ApplyPreferences(draft.clone()));
                }
                if icon_text_button(
                    ui,
                    pal,
                    Icon::Close,
                    "Cancel",
                    ButtonKind::Outline,
                    true,
                    92.0,
                )
                .clicked()
                {
                    close = Some(DialogResult::Close);
                }
            });
        });

        if reset_defaults {
            let default = Settings::default();
            let keep_dir = draft.sketchbook_dir.clone();
            let keep_cli = draft.cli_path.clone();
            *draft = default;
            draft.sketchbook_dir = if keep_dir.trim().is_empty() {
                draft.sketchbook_dir.clone()
            } else {
                keep_dir
            };
            draft.cli_path = keep_cli;
            *urls_text = String::new();
            *error = None;
        }

        if let Some(DialogResult::ApplyPreferences(mut settings)) = close {
            // Validate additional URLs and parse them from the text area.
            let mut urls = Vec::new();
            let mut bad: Option<String> = None;
            for line in urls_text.lines() {
                let line = line.trim();
                if line.is_empty() || line.starts_with('#') {
                    continue;
                }
                if !(line.starts_with("https://") || line.starts_with("http://")) {
                    bad = Some(format!(
                        "Invalid Boards Manager URL: `{line}`. URLs must start with http:// or https://."
                    ));
                    break;
                }
                urls.push(line.to_owned());
            }
            if let Some(msg) = bad {
                *error = Some(msg);
                return None;
            }
            settings.additional_urls = urls;
            if settings.sketchbook_dir.trim().is_empty() {
                settings.sketchbook_dir = crate::settings::default_sketchbook_dir()
                    .to_string_lossy()
                    .into_owned();
            }
            return Some(DialogResult::ApplyPreferences(settings));
        }
        close
    }

    // ==================================================================
    // Board & Port selection
    // ==================================================================

    #[allow(clippy::too_many_arguments)]
    fn dialog_boards_config(
        &mut self,
        ui: &mut Ui,
        pal: &Palette,
        draft: &mut BoardsConfig,
        details: &mut Option<crate::model::BoardDetails>,
        loading_details: &mut bool,
        error: &mut Option<String>,
        ctx: &egui::Context,
    ) -> Option<DialogResult> {
        ui.set_width(760.0);
        ui.label(
            RichText::new("Select Other Board and Port")
                .font(bold(19.0))
                .color(pal.text),
        );
        ui.add_space(2.0);
        ui.label(
            RichText::new("Choose a board and the port it is connected to.")
                .font(font(12.5))
                .color(pal.text_muted),
        );
        ui.add_space(10.0);

        let filter_id = Id::unique("boards-dialog-filter");
        let mut filter: String = ui
            .memory(|m| m.data.get_temp::<String>(filter_id))
            .unwrap_or_default();
        Frame::NONE
            .fill(pal.input_bg)
            .stroke(Stroke::new(1.0, pal.input_border))
            .corner_radius(CornerRadius::same(4))
            .inner_margin(Margin::symmetric(8, 5))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let (r, _) = ui.allocate_exact_size(vec2(15.0, 15.0), Sense::hover());
                    paint_icon(ui.painter(), r, Icon::Search, pal.text_muted, 1.8);
                    ui.add(
                        TextEdit::singleline(&mut filter)
                            .id(Id::unique("boards-dialog-filter-edit"))
                            .frame(Frame::NONE)
                            .desired_width(ui.available_width() - 4.0)
                            .hint_text(
                                RichText::new("Search boards...")
                                    .font(font(13.0))
                                    .color(pal.text_faint),
                            )
                            .text_color(pal.text),
                    );
                });
            });
        ui.memory_mut(|m| m.data.insert_temp(filter_id, filter.clone()));
        let filter_lc = filter.trim().to_lowercase();
        ui.add_space(8.0);

        let mut clicked_board: Option<Board> = None;
        let mut clicked_port: Option<Port> = None;
        let mut clear_port = false;
        let col_h = 300.0f32.min((ctx.content_rect().height() - 430.0).clamp(170.0, 300.0));
        let avail = ui.available_width();
        let col_gap = 14.0;
        let col_w = (avail - col_gap) / 2.0;

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = col_gap;
            // ---------- Boards column -------------------------------------
            ui.allocate_ui_with_layout(vec2(col_w, col_h + 24.0), Layout::top_down(Align::LEFT), |ui| {
                ui.label(RichText::new("BOARDS").font(semibold(11.5)).color(pal.text_muted));
                ui.add_space(3.0);
                Frame::NONE
                    .fill(pal.input_bg)
                    .stroke(Stroke::new(1.0, pal.border))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::same(4))
                    .show(ui, |ui| {
                        ScrollArea::vertical()
                            .id_salt("dialog-boards-scroll")
                            .max_height(col_h)
                            .min_scrolled_height(col_h)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                let mut last_platform = String::new();
                                let mut count = 0usize;
                                for board in &self.boards {
                                    if !filter_lc.is_empty()
                                        && !board.name.to_lowercase().contains(&filter_lc)
                                        && !board.fqbn.to_lowercase().contains(&filter_lc)
                                        && !board.platform_name.to_lowercase().contains(&filter_lc)
                                    {
                                        continue;
                                    }
                                    count += 1;
                                    let plat = if board.platform_name.is_empty() {
                                        board.platform_id.clone()
                                    } else {
                                        board.platform_name.clone()
                                    };
                                    if plat != last_platform {
                                        ui.add_space(4.0);
                                        ui.label(
                                            RichText::new(truncate_str(&plat, 34))
                                                .font(semibold(10.5))
                                                .color(pal.text_faint),
                                        );
                                        last_platform = plat.clone();
                                    }
                                    let selected = draft.fqbn() == Some(board.fqbn.as_str());
                                    let (rect, resp) = ui.allocate_exact_size(
                                        vec2(ui.available_width(), 28.0),
                                        Sense::click(),
                                    );
                                    if selected {
                                        let scroll_id = Id::unique("boards-dialog-scroll-selected");
                                        let need = ui.memory(|m| m.data.get_temp::<bool>(scroll_id)).unwrap_or(false);
                                        if need {
                                            ui.scroll_to_rect(rect, Some(Align::Center));
                                            ui.memory_mut(|m| m.data.insert_temp(scroll_id, false));
                                        }
                                    }
                                    let p = ui.painter_at(rect);
                                    if selected {
                                        p.rect_filled(rect, CornerRadius::same(4), pal.selected_bg);
                                    } else if resp.hovered() {
                                        p.rect_filled(rect, CornerRadius::same(4), pal.hover_bg);
                                    }
                                    let dot_x = rect.left() + 13.0;
                                    let cy = rect.center().y;
                                    if selected {
                                        p.circle_filled(pos2(dot_x, cy), 4.5, pal.accent);
                                    } else {
                                        p.circle_stroke(pos2(dot_x, cy), 4.0, Stroke::new(1.2, pal.border_strong));
                                    }
                                    p.text(
                                        pos2(rect.left() + 26.0, cy),
                                        Align2::LEFT_CENTER,
                                        truncate_str(&board.name, 34),
                                        if selected { semibold(13.0) } else { font(13.0) },
                                        pal.text,
                                    );
                                    if resp.on_hover_text(format!("{} — {}", board.fqbn, plat)).clicked() {
                                        clicked_board = Some(board.clone());
                                    }
                                }
                                if count == 0 {
                                    ui.add_space(18.0);
                                    ui.vertical_centered(|ui| {
                                        ui.label(
                                            RichText::new(if self.boards.is_empty() {
                                                "No boards installed. Open Boards Manager to install a core."
                                            } else {
                                                "No boards match your search."
                                            })
                                            .font(font(12.5))
                                            .color(pal.text_muted),
                                        );
                                    });
                                }
                            });
                    });
            });

            // ---------- Ports column ---------------------------------------
            ui.allocate_ui_with_layout(vec2(col_w, col_h + 24.0), Layout::top_down(Align::LEFT), |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("PORTS").font(semibold(11.5)).color(pal.text_muted));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if draft.port.is_some() {
                            if ui
                                .add(egui::Button::new(RichText::new("Clear").font(font(11.5)).color(pal.accent)).frame(false))
                                .on_hover_text("Select no port")
                                .clicked()
                            {
                                clear_port = true;
                            }
                        }
                    });
                });
                ui.add_space(3.0);
                Frame::NONE
                    .fill(pal.input_bg)
                    .stroke(Stroke::new(1.0, pal.border))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::same(4))
                    .show(ui, |ui| {
                        ScrollArea::vertical()
                            .id_salt("dialog-ports-scroll")
                            .max_height(col_h)
                            .min_scrolled_height(col_h)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                for port in &self.ports {
                                    let selected = draft.port.as_ref().map(|p| p.address == port.address).unwrap_or(false);
                                    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 42.0), Sense::click());
                                    let p = ui.painter_at(rect);
                                    if selected {
                                        p.rect_filled(rect, CornerRadius::same(4), pal.selected_bg);
                                    } else if resp.hovered() {
                                        p.rect_filled(rect, CornerRadius::same(4), pal.hover_bg);
                                    }
                                    let dot_x = rect.left() + 13.0;
                                    let cy = rect.center().y;
                                    if selected {
                                        p.circle_filled(pos2(dot_x, cy), 4.5, pal.accent);
                                    } else {
                                        p.circle_stroke(pos2(dot_x, cy), 4.0, Stroke::new(1.2, pal.border_strong));
                                    }
                                    let board_name = self
                                        .boards
                                        .iter()
                                        .find(|b| Some(b.fqbn.as_str()) == port.fqbn.as_deref())
                                        .map(|b| b.name.clone())
                                        .or_else(|| port.board_name.clone());
                                    p.text(
                                        pos2(rect.left() + 26.0, rect.top() + 8.0),
                                        Align2::LEFT_TOP,
                                        port.address.clone(),
                                        semibold(13.0),
                                        pal.text,
                                    );
                                    let sub = match board_name {
                                        Some(b) => format!("{b}  ·  {}", port.protocol_label),
                                        None => format!("{}  ·  Unknown board", port.protocol_label),
                                    };
                                    p.text(
                                        pos2(rect.left() + 26.0, rect.top() + 24.0),
                                        Align2::LEFT_TOP,
                                        truncate_str(&sub, 42),
                                        font(11.5),
                                        pal.text_muted,
                                    );
                                    if resp.clicked() {
                                        clicked_port = Some(port.clone());
                                    }
                                }
                                // Show a manually selected port that isn't currently detected.
                                if let Some(selected) = &draft.port {
                                    if !self.ports.iter().any(|p| p.address == selected.address) {
                                        ui.add_space(4.0);
                                        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 42.0), Sense::hover());
                                        let p = ui.painter_at(rect);
                                        p.rect_filled(rect, CornerRadius::same(4), pal.selected_bg);
                                        p.circle_filled(pos2(rect.left() + 13.0, rect.center().y), 4.5, pal.accent);
                                        p.text(pos2(rect.left() + 26.0, rect.top() + 8.0), Align2::LEFT_TOP, &selected.address, semibold(13.0), pal.text);
                                        p.text(pos2(rect.left() + 26.0, rect.top() + 24.0), Align2::LEFT_TOP, "Not currently detected", font(11.5), pal.warning);
                                    }
                                }
                                if self.ports.is_empty() && draft.port.is_none() {
                                    ui.add_space(18.0);
                                    ui.vertical_centered(|ui| {
                                        ui.label(
                                            RichText::new("No ports detected. Connect a board and refresh.")
                                                .font(font(12.5))
                                                .color(pal.text_muted),
                                        );
                                    });
                                }
                            });
                    });
            });
        });

        if let Some(port) = clicked_port {
            draft.port = Some(port);
        }
        if clear_port {
            draft.port = None;
        }
        if let Some(board) = clicked_board {
            let changed = draft.fqbn() != Some(board.fqbn.as_str());
            draft.board = Some(board.clone());
            if changed {
                draft.options.clear();
                *error = None;
                if let Some(cached) = self.board_details.get(&board.fqbn).cloned() {
                    apply_details_to_draft(draft, &cached);
                    *details = Some(cached);
                    *loading_details = false;
                } else {
                    *details = None;
                    *loading_details = true;
                    self.request_board_details(&board.fqbn, ctx);
                }
            }
        }

        // ---------- Board options ---------------------------------------------
        ui.add_space(10.0);
        Frame::NONE
            .fill(pal.panel_bg)
            .stroke(Stroke::new(1.0, pal.border))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(Margin::symmetric(12, 9))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let selected_board = draft.board.clone();
                if let Some(board) = &selected_board {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("Configuration for {}", board.name))
                                .font(semibold(12.5))
                                .color(pal.text),
                        );
                        ui.label(
                            RichText::new(board.fqbn.clone())
                                .font(super::theme::mono(11.5))
                                .color(pal.text_faint),
                        );
                        if *loading_details {
                            ui.spinner();
                        }
                    });
                    if *loading_details {
                        ui.label(
                            RichText::new("Loading board options...")
                                .font(font(12.0))
                                .color(pal.text_muted),
                        );
                    } else if let Some(det) = details.as_ref() {
                        if det.options.is_empty() {
                            ui.label(
                                RichText::new("This board has no configurable options.")
                                    .font(font(12.0))
                                    .color(pal.text_muted),
                            );
                        } else {
                            ui.add_space(4.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = vec2(14.0, 6.0);
                                for opt in &det.options {
                                    let current = draft
                                        .options
                                        .get(&opt.option)
                                        .cloned()
                                        .or_else(|| {
                                            opt.values
                                                .iter()
                                                .find(|v| v.selected)
                                                .map(|v| v.value.clone())
                                        })
                                        .or_else(|| opt.values.first().map(|v| v.value.clone()))
                                        .unwrap_or_default();
                                    let mut selected = current.clone();
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(format!("{}:", opt.label))
                                                .font(semibold(12.0))
                                                .color(pal.text_muted),
                                        );
                                        egui::ComboBox::from_id_salt((
                                            "board-opt",
                                            &board.fqbn,
                                            &opt.option,
                                        ))
                                        .width(190.0)
                                        .selected_text(
                                            opt.values
                                                .iter()
                                                .find(|v| v.value == selected)
                                                .map(|v| v.label.clone())
                                                .unwrap_or_else(|| selected.clone()),
                                        )
                                        .show_ui(
                                            ui,
                                            |ui| {
                                                for val in &opt.values {
                                                    if ui
                                                        .selectable_label(
                                                            selected == val.value,
                                                            &val.label,
                                                        )
                                                        .clicked()
                                                    {
                                                        selected = val.value.clone();
                                                    }
                                                }
                                            },
                                        );
                                    });
                                    if selected != current {
                                        draft.options.insert(opt.option.clone(), selected);
                                    }
                                }
                            });
                        }
                    } else if error.is_none() {
                        ui.label(
                            RichText::new(
                                "Select the board again to load its configuration options.",
                            )
                            .font(font(12.0))
                            .color(pal.text_muted),
                        );
                    }
                } else {
                    ui.label(
                        RichText::new("Select a board from the list above.")
                            .font(font(12.5))
                            .color(pal.text_muted),
                    );
                }
                if let Some(err) = error.as_ref() {
                    ui.add_space(4.0);
                    ui.label(RichText::new(err.clone()).font(font(12.0)).color(pal.error));
                }
            });

        ui.add_space(12.0);
        ui.separator();
        ui.add_space(10.0);
        let mut close: Option<DialogResult> = None;
        ui.horizontal(|ui| {
            let can_ok = draft.board.is_some();
            if icon_text_button(
                ui,
                pal,
                Icon::Refresh,
                "Refresh Ports",
                ButtonKind::Ghost,
                self.cli.is_some(),
                0.0,
            )
            .clicked()
            {
                self.refresh_boards(ctx);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if icon_text_button(
                    ui,
                    pal,
                    Icon::Check,
                    "OK",
                    ButtonKind::Primary,
                    can_ok,
                    84.0,
                )
                .clicked()
                {
                    close = Some(DialogResult::BoardsConfirm(draft.clone()));
                }
                if icon_text_button(
                    ui,
                    pal,
                    Icon::Close,
                    "Cancel",
                    ButtonKind::Outline,
                    true,
                    92.0,
                )
                .clicked()
                {
                    close = Some(DialogResult::Close);
                }
            });
        });
        if close.is_none() && error.is_none() && draft.board.is_none() {
            // Keep the dialog open without an error banner; OK is simply disabled.
        }
        close
    }

    // ==================================================================
    // About
    // ==================================================================

    fn dialog_about(&mut self, ui: &mut Ui, pal: &Palette) -> Option<DialogResult> {
        ui.set_width(540.0);
        ui.vertical_centered(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(80.0, 64.0), Sense::hover());
            paint_arduino_logo(ui.painter(), r.shrink(4.0), pal.accent);
            ui.add_space(4.0);
            ui.label(RichText::new("Arduino Ride").font(bold(24.0)).color(pal.text));
            ui.label(
                RichText::new(format!("Version {}", env!("CARGO_PKG_VERSION")))
                    .font(semibold(13.0))
                    .color(pal.text_muted),
            );
            ui.add_space(10.0);
            ui.label(
                RichText::new(
                    "A native desktop rewrite of the Arduino IDE 2.x, written from scratch in Rust with egui. It keeps the Arduino IDE workflow and look while compiling and uploading real sketches through arduino-cli.",
                )
                .font(font(13.0))
                .color(pal.text),
            );
        });
        ui.add_space(14.0);
        Frame::NONE
            .fill(pal.panel_bg)
            .stroke(Stroke::new(1.0, pal.border))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(Margin::same(12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                about_row(
                    ui,
                    pal,
                    "Arduino CLI",
                    self.cli_version.as_deref().unwrap_or("not connected"),
                );
                if let Some(cli) = &self.cli {
                    about_row(ui, pal, "CLI path", &cli.path().to_string_lossy());
                }
                about_row(
                    ui,
                    pal,
                    "CLI config",
                    &self.cli_config_file.to_string_lossy(),
                );
                about_row(ui, pal, "Settings", &self.settings_file.to_string_lossy());
                about_row(
                    ui,
                    pal,
                    "License",
                    "AGPL-3.0-or-later (same as Arduino IDE 2.x)",
                );
                about_row(
                    ui,
                    pal,
                    "Upstream project",
                    "github.com/arduino/arduino-ide",
                );
            });
        ui.add_space(10.0);
        ui.label(
            RichText::new(
                "Arduino is a trademark of Arduino SA. This project is an independent rewrite and is not affiliated with or endorsed by Arduino SA.",
            )
            .font(font(11.5))
            .color(pal.text_faint),
        );
        ui.add_space(12.0);
        let mut close = None;
        ui.horizontal(|ui| {
            if icon_text_button(
                ui,
                pal,
                Icon::External,
                "Arduino IDE on GitHub",
                ButtonKind::Ghost,
                true,
                0.0,
            )
            .clicked()
            {
                let _ = open::that("https://github.com/arduino/arduino-ide");
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if icon_text_button(
                    ui,
                    pal,
                    Icon::Check,
                    "Close",
                    ButtonKind::Primary,
                    true,
                    88.0,
                )
                .clicked()
                {
                    close = Some(DialogResult::Close);
                }
            });
        });
        close
    }

    // ==================================================================
    // Toasts
    // ==================================================================

    pub fn render_toasts(&mut self, ctx: &egui::Context) {
        if self.toasts.is_empty() {
            return;
        }
        let pal = self.palette.clone();
        let toasts = self.toasts.clone();
        let mut dismiss: Vec<u64> = Vec::new();
        egui::Area::new(Id::unique("arduino-ride-toasts"))
            .order(egui::Order::Foreground)
            .anchor(Align2::RIGHT_BOTTOM, vec2(-14.0, -36.0))
            .interactable(true)
            .show(ctx, |ui| {
                ui.set_width(370.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 8.0;
                    for toast in toasts.iter() {
                        let (accent, icon) = match toast.kind {
                            ToastKind::Info => (pal.info, Icon::Info),
                            ToastKind::Success => (pal.success, Icon::Success),
                            ToastKind::Warning => (pal.warning, Icon::Warning),
                            ToastKind::Error => (pal.error, Icon::Error),
                            ToastKind::Progress => (pal.accent, Icon::Refresh),
                        };
                        Frame::NONE
                            .fill(pal.card_bg)
                            .stroke(Stroke::new(1.0, pal.border_strong))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::same(0))
                            .show(ui, |ui| {
                                ui.set_width(370.0);
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 0.0;
                                    // Color bar
                                    let (bar_rect, _) =
                                        ui.allocate_exact_size(vec2(4.0, 46.0), Sense::hover());
                                    ui.painter().rect_filled(
                                        egui::Rect::from_min_max(
                                            pos2(bar_rect.left(), bar_rect.top()),
                                            pos2(bar_rect.right(), bar_rect.bottom()),
                                        ),
                                        CornerRadius {
                                            nw: 8,
                                            sw: 8,
                                            ne: 0,
                                            se: 0,
                                        },
                                        accent,
                                    );
                                    ui.add_space(10.0);
                                    if toast.kind == ToastKind::Progress {
                                        ui.spinner();
                                    } else {
                                        let (ir, _) = ui
                                            .allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                                        paint_icon(ui.painter(), ir, icon, accent, 2.0);
                                    }
                                    ui.add_space(9.0);
                                    ui.vertical(|ui| {
                                        ui.add_space(8.0);
                                        ui.set_max_width(292.0);
                                        ui.label(
                                            RichText::new(&toast.title)
                                                .font(semibold(13.0))
                                                .color(pal.text),
                                        );
                                        if let Some(detail) = &toast.detail {
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(truncate_str(detail, 220))
                                                        .font(font(12.0))
                                                        .color(pal.text_muted),
                                                )
                                                .wrap(),
                                            );
                                        }
                                        ui.add_space(6.0);
                                    });
                                    ui.with_layout(Layout::top_down(Align::RIGHT), |ui| {
                                        ui.add_space(4.0);
                                        if icon_button(ui, &pal, Icon::Close, "Dismiss", true, 22.0)
                                            .clicked()
                                        {
                                            dismiss.push(toast.id);
                                        }
                                    });
                                });
                            });
                    }
                });
            });
        for id in dismiss {
            self.dismiss_toast(id);
        }
    }
}

// ======================================================================
// Free helpers for dialog contents
// ======================================================================

fn section_title(ui: &mut Ui, pal: &Palette, title: &str) {
    ui.add_space(2.0);
    ui.label(RichText::new(title).font(semibold(12.0)).color(pal.accent));
    ui.add_space(2.0);
}

fn pref_row(ui: &mut Ui, _pal: &Palette, label: &str, add: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            vec2(186.0, 26.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.label(
                    RichText::new(label)
                        .font(font(13.0))
                        .color(ui.visuals().text_color()),
                );
            },
        );
        add(ui);
    });
}

fn about_row(ui: &mut Ui, pal: &Palette, label: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            vec2(110.0, 20.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.label(
                    RichText::new(label)
                        .font(semibold(12.0))
                        .color(pal.text_muted),
                );
            },
        );
        ui.add(egui::Label::new(RichText::new(value).font(font(12.5)).color(pal.text)).wrap());
    });
}

#[allow(clippy::too_many_arguments)]
fn dialog_input(
    ui: &mut Ui,
    pal: &Palette,
    title: &str,
    label: &str,
    value: &mut String,
    purpose: &InputPurpose,
    error: &Option<String>,
    focus: &mut bool,
) -> Option<DialogResult> {
    ui.set_width(460.0);
    ui.label(RichText::new(title).font(bold(18.0)).color(pal.text));
    ui.add_space(6.0);
    ui.label(RichText::new(label).font(font(13.0)).color(pal.text));
    ui.add_space(4.0);
    if *focus {
        ui.ctx()
            .memory_mut(|m| m.request_focus(Id::unique("dialog-input")));
        *focus = false;
    }
    let resp = ui.add(
        TextEdit::singleline(value)
            .id(Id::unique("dialog-input"))
            .desired_width(ui.available_width())
            .text_color(pal.text)
            .background_color(pal.input_bg),
    );
    if let Some(err) = error {
        ui.add_space(4.0);
        ui.label(RichText::new(err).font(font(12.0)).color(pal.error));
    }
    let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    ui.add_space(12.0);
    let mut close = None;
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if icon_text_button(ui, pal, Icon::Check, "OK", ButtonKind::Primary, true, 84.0)
                .clicked()
                || enter
            {
                close = Some(DialogResult::InputConfirm {
                    value: value.clone(),
                    purpose: purpose.clone(),
                });
            }
            if icon_text_button(
                ui,
                pal,
                Icon::Close,
                "Cancel",
                ButtonKind::Outline,
                true,
                92.0,
            )
            .clicked()
            {
                close = Some(DialogResult::Close);
            }
        });
    });
    close
}

fn dialog_confirm(
    ui: &mut Ui,
    pal: &Palette,
    title: &str,
    message: &str,
    confirm_label: &str,
    danger: bool,
    action: &ConfirmAction,
) -> Option<DialogResult> {
    ui.set_width(460.0);
    ui.label(RichText::new(title).font(bold(18.0)).color(pal.text));
    ui.add_space(8.0);
    ui.add(egui::Label::new(RichText::new(message).font(font(13.5)).color(pal.text)).wrap());
    ui.add_space(14.0);
    let mut close = None;
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if icon_text_button(
                ui,
                pal,
                if danger { Icon::Trash } else { Icon::Check },
                confirm_label,
                if danger {
                    ButtonKind::Danger
                } else {
                    ButtonKind::Primary
                },
                true,
                0.0,
            )
            .clicked()
            {
                close = Some(DialogResult::Confirm(action.clone()));
            }
            if icon_text_button(
                ui,
                pal,
                Icon::Close,
                "Cancel",
                ButtonKind::Outline,
                true,
                92.0,
            )
            .clicked()
            {
                close = Some(DialogResult::Close);
            }
        });
    });
    close
}

fn dialog_unsaved(ui: &mut Ui, pal: &Palette, name: &str) -> Option<DialogResult> {
    ui.set_width(480.0);
    ui.label(
        RichText::new("Save Changes")
            .font(bold(18.0))
            .color(pal.text),
    );
    ui.add_space(8.0);
    ui.add(
        egui::Label::new(
            RichText::new(format!(
                "Do you want to save the changes you made to {name}? Your changes will be lost if you don't save them."
            ))
            .font(font(13.5))
            .color(pal.text),
        )
        .wrap(),
    );
    ui.add_space(14.0);
    let mut close = None;
    ui.horizontal(|ui| {
        if ui
            .add(
                egui::Button::new(
                    RichText::new("Don't Save")
                        .font(semibold(12.5))
                        .color(pal.error),
                )
                .fill(Color32::TRANSPARENT)
                .stroke(Stroke::new(1.0, pal.error.gamma_multiply(0.6)))
                .corner_radius(CornerRadius::same(4)),
            )
            .clicked()
        {
            close = Some(DialogResult::UnsavedDiscard);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if icon_text_button(ui, pal, Icon::Save, "Save", ButtonKind::Primary, true, 92.0)
                .clicked()
            {
                close = Some(DialogResult::UnsavedSave);
            }
            if icon_text_button(
                ui,
                pal,
                Icon::Close,
                "Cancel",
                ButtonKind::Outline,
                true,
                92.0,
            )
            .clicked()
            {
                close = Some(DialogResult::Close);
            }
        });
    });
    close
}

fn dialog_setup(
    ui: &mut Ui,
    pal: &Palette,
    plan: &MigrationPlan,
    keep_both: &mut bool,
    error: &Option<String>,
) -> Option<DialogResult> {
    ui.set_width(720.0);
    ui.label(
        RichText::new("Set up Arduino Ride")
            .font(bold(20.0))
            .color(pal.text),
    );
    ui.add_space(2.0);
    ui.label(
        RichText::new(
            "Bring over everything from your existing Arduino IDE in one step. Libraries, cores, sketches and board packages are reused in place — nothing is duplicated.",
        )
        .font(font(12.5))
        .color(pal.text_muted),
    );
    ui.add_space(9.0);

    if let Some(err) = error {
        Frame::NONE
            .fill(pal.error_bg)
            .corner_radius(CornerRadius::same(6))
            .inner_margin(Margin::symmetric(10, 7))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(err).font(font(12.5)).color(pal.error));
            });
        ui.add_space(8.0);
    }

    let has_data = plan.has_original_setup || plan.has_any_data();
    let mut close_result: Option<DialogResult> = None;

    ScrollArea::vertical()
        .id_salt("setup-dialog-scroll")
        .max_height(420.0)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.set_width(ui.available_width() - 6.0);

            if !has_data {
                Frame::NONE
                    .fill(pal.info_bg)
                    .stroke(Stroke::new(1.0, pal.border))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::same(14))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(
                            RichText::new("No existing Arduino IDE setup was found")
                                .font(semibold(14.0))
                                .color(pal.text),
                        );
                        ui.add_space(3.0);
                        ui.label(
                            RichText::new(
                                "Arduino Ride will use the default Arduino sketchbook and Arduino CLI directories. If you install or run the original Arduino IDE later, you can import everything from File > Import Settings and Libraries from Arduino IDE...",
                            )
                            .font(font(12.5))
                            .color(pal.text_muted),
                        );
                    });
                return;
            }

            // ---- Sources found -----------------------------------------------
            ui.label(
                RichText::new("FOUND ON THIS PC")
                    .font(semibold(11.5))
                    .color(pal.text_muted),
            );
            ui.add_space(4.0);
            Frame::NONE
                .fill(pal.panel_bg)
                .stroke(Stroke::new(1.0, pal.border))
                .corner_radius(CornerRadius::same(7))
                .inner_margin(Margin::symmetric(12, 9))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    if plan.sources.is_empty() {
                        ui.horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(vec2(15.0, 15.0), Sense::hover());
                            paint_icon(ui.painter(), r, Icon::Folder, pal.success, 1.9);
                            ui.label(
                                RichText::new(
                                    "Existing Arduino data folders (sketchbook, cores or libraries)",
                                )
                                .font(font(12.5))
                                .color(pal.text),
                            );
                        });
                    }
                    for source in &plan.sources {
                        ui.horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(vec2(15.0, 15.0), Sense::hover());
                            paint_icon(ui.painter(), r, Icon::Success, pal.success, 2.0);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(source).font(font(12.5)).color(pal.text),
                                )
                                .wrap(),
                            );
                        });
                        ui.add_space(1.0);
                    }
                    if let Some(install) = &plan.original_install {
                        ui.horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(vec2(15.0, 15.0), Sense::hover());
                            paint_icon(ui.painter(), r, Icon::Desktop, pal.success, 1.9);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(format!(
                                        "Original IDE application: {}",
                                        install.describe()
                                    ))
                                    .font(font(12.5))
                                    .color(pal.text),
                                )
                                .wrap(),
                            );
                        });
                    }
                });
            ui.add_space(9.0);

            // ---- Inventory pills --------------------------------------------
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                let stats: Vec<(Icon, String)> = vec![
                    (Icon::Settings, format!("{} settings", plan.prefs.value_count())),
                    (
                        Icon::Library,
                        format!(
                            "{} libraries{}",
                            plan.total_libraries(),
                            if plan.user_libraries > 0 {
                                format!(" ({} user)", plan.user_libraries)
                            } else {
                                String::new()
                            }
                        ),
                    ),
                    (Icon::Board, format!("{} cores", plan.installed_cores)),
                    (Icon::Sketch, format!("{} sketches", plan.sketches)),
                    (Icon::Clock, format!("{} recent", plan.recent_sketches)),
                    (Icon::External, format!("{} board URLs", plan.board_urls)),
                ];
                for (icon, text) in stats {
                    setup_stat_pill(ui, pal, icon, &text);
                }
            });
            ui.add_space(10.0);

            // ---- Detailed list ----------------------------------------------
            Frame::NONE
                .fill(pal.card_bg)
                .stroke(Stroke::new(1.0, pal.border))
                .corner_radius(CornerRadius::same(7))
                .inner_margin(Margin::symmetric(12, 9))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new("Everything that will be imported")
                            .font(semibold(12.5))
                            .color(pal.text),
                    );
                    ui.add_space(3.0);
                    let lines: Vec<String> = vec![
                        "Arduino IDE 1.x and 2.x preferences: theme, font size, zoom, compile/upload verbosity, auto-verify, warnings, sketchbook options".to_owned(),
                        "Serial Monitor defaults (baud rate, line ending, autoscroll, timestamps)".to_owned(),
                        "Last selected board, port, programmer and recently opened sketches".to_owned(),
                        format!(
                            "Additional Boards Manager URLs: {}",
                            if plan.board_urls == 0 {
                                "none".to_owned()
                            } else {
                                format!("{}", plan.board_urls)
                            }
                        ),
                        format!(
                            "Sketchbook and libraries: {}",
                            plan.user_dir
                                .as_ref()
                                .map(|p| p.display().to_string())
                                .unwrap_or_default()
                        ),
                        format!(
                            "Cores and board packages: {}",
                            plan.data_dir
                                .as_ref()
                                .map(|p| p.display().to_string())
                                .unwrap_or_default()
                        ),
                    ];
                    for line in lines {
                        ui.horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                            paint_icon(ui.painter(), r, Icon::Check, pal.success, 2.0);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(line).font(font(12.0)).color(pal.text),
                                )
                                .wrap(),
                            );
                        });
                    }
                    ui.add_space(3.0);
                    ui.label(
                        RichText::new(
                            "Arduino Ride uses the same folders as the original IDE, so every sketch, library, core and board package stays available with no copying.",
                        )
                        .font(font(11.5))
                        .color(pal.text_muted),
                    );
                });
        });

    if has_data {
        // Keep the after-import choice outside the scroll area so both
        // options are always visible without scrolling.
        ui.add_space(8.0);
        ui.label(
            RichText::new("AFTER IMPORT")
                .font(semibold(11.5))
                .color(pal.text_muted),
        );
        ui.add_space(4.0);
        setup_choice_card(
            ui,
            pal,
            keep_both,
            true,
            true,
            Some("Recommended"),
            "Keep both IDEs",
            &[
                "Both Arduino IDE and Arduino Ride stay installed. They share the same sketchbook, libraries, cores and board packages, so projects work in either app.".to_owned(),
            ],
        );
        ui.add_space(5.0);
        if let Some(install) = &plan.original_install {
            let detail = if install.portable {
                format!(
                    "Removes only the Arduino IDE application folder ({}). Your sketchbook, libraries, cores, board URLs and imported settings are kept.",
                    install
                        .install_location
                        .as_ref()
                        .map(|p| p.display().to_string())
                        .unwrap_or_else(|| install.display_name.clone())
                )
            } else {
                format!(
                    "Runs the original Arduino IDE uninstaller ({}). Your sketchbook, libraries, cores, board URLs and imported settings are kept. The uninstaller may show its own window or ask for administrator permission.",
                    install.describe()
                )
            };
            setup_choice_card(
                ui,
                pal,
                keep_both,
                false,
                true,
                Some("Removes original app"),
                "Uninstall the original Arduino IDE after importing",
                &[detail],
            );
        } else {
            Frame::NONE
                .fill(pal.panel_bg)
                .stroke(Stroke::new(1.0, pal.border))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(Margin::symmetric(12, 9))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new("Uninstall the original Arduino IDE after importing")
                            .font(semibold(12.5))
                            .color(pal.text_muted),
                    );
                    ui.label(
                        RichText::new(
                            "Not available: no installed Arduino IDE with an uninstaller was found. Only its configuration/data folders were detected, so there is nothing to uninstall - keep both.",
                        )
                        .font(font(11.5))
                        .color(pal.text_muted),
                    );
                });
        }
    }

    ui.add_space(10.0);
    ui.separator();
    ui.add_space(9.0);
    ui.horizontal(|ui| {
        if has_data {
            ui.label(
                RichText::new("Tip: you can run this import again from File > Import.")
                    .font(font(11.5))
                    .color(pal.text_faint),
            );
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if has_data {
                if icon_text_button(
                    ui,
                    pal,
                    Icon::Check,
                    "Import everything",
                    ButtonKind::Primary,
                    true,
                    0.0,
                )
                .clicked()
                {
                    close_result = Some(DialogResult::ApplySetup(plan.clone(), *keep_both));
                }
                if icon_text_button(
                    ui,
                    pal,
                    Icon::Close,
                    "Skip for now",
                    ButtonKind::Outline,
                    true,
                    0.0,
                )
                .clicked()
                {
                    close_result = Some(DialogResult::SkipSetup);
                }
            } else if icon_text_button(
                ui,
                pal,
                Icon::Check,
                "Continue",
                ButtonKind::Primary,
                true,
                0.0,
            )
            .clicked()
            {
                close_result = Some(DialogResult::SkipSetup);
            }
        });
    });
    close_result
}

fn setup_stat_pill(ui: &mut Ui, pal: &Palette, icon: Icon, text: &str) -> () {
    Frame::NONE
        .fill(pal.info_bg)
        .stroke(Stroke::new(1.0, pal.border))
        .corner_radius(CornerRadius::same(13))
        .inner_margin(Margin::symmetric(9, 4))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                let (r, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                paint_icon(ui.painter(), r, icon, pal.accent, 1.8);
                ui.label(RichText::new(text).font(semibold(11.5)).color(pal.text));
            });
        });
}

#[allow(clippy::too_many_arguments)]
fn setup_choice_card(
    ui: &mut Ui,
    pal: &Palette,
    selected_value: &mut bool,
    this_value: bool,
    enabled: bool,
    badge: Option<&str>,
    title: &str,
    detail: &[String],
) {
    let selected = *selected_value == this_value;
    let fill = if selected {
        pal.selected_bg
    } else {
        pal.card_bg
    };
    let stroke = if selected {
        Stroke::new(1.5, pal.accent)
    } else {
        Stroke::new(1.0, pal.border)
    };
    let response = Frame::NONE
        .fill(fill)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(7))
        .inner_margin(Margin::symmetric(12, 9))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let radio = ui.add_enabled(
                    enabled,
                    egui::RadioButton::new(if enabled { selected } else { false }, title),
                );
                if let Some(b) = badge {
                    super::widgets::pill(ui, pal, b, pal.info_bg, pal.accent, 10.5);
                }
                if enabled && radio.clicked() {
                    *selected_value = this_value;
                }
            });
            for line in detail {
                ui.add(
                    egui::Label::new(RichText::new(line).font(font(11.5)).color(pal.text_muted))
                        .wrap(),
                );
            }
        })
        .response
        .interact(if enabled {
            Sense::click()
        } else {
            Sense::hover()
        });
    if enabled && response.clicked() {
        *selected_value = this_value;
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

#[allow(dead_code)]
fn _unused(_: &BTreeMap<String, String>, _: &mut Port, _: InputKind) {}
