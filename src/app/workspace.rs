//! Central workspace: editor tabs, find/replace bar, code editor and welcome screen.

use super::editor;
use super::icons::{paint_duino_logo, paint_icon, Icon};
use super::state::*;
use super::theme::{bold, font, semibold, Palette};
use super::widgets::{chip, icon_button, icon_text_button, ButtonKind};
use super::DuinoRideApp;
use eframe::egui::{
    self, pos2, vec2, Align, Align2, CornerRadius, Frame, Id, Key, Layout, Margin, Rect, RichText,
    ScrollArea, Sense, Stroke, TextEdit, Ui,
};
use std::path::PathBuf;

#[derive(Clone)]
struct TabInfo {
    index: usize,
    name: String,
    dirty: bool,
}

impl DuinoRideApp {
    pub fn render_workspace(&mut self, ui: &mut Ui) {
        let pal = self.palette.clone();
        let ctx = ui.ctx().clone();
        ui.painter()
            .rect_filled(ui.max_rect(), CornerRadius::ZERO, pal.editor_bg);

        if self.sketch.is_none() {
            self.render_welcome(ui, &pal);
            return;
        }
        if self.open_files.is_empty() {
            self.render_no_open_files(ui, &pal);
            return;
        }

        // ---- Tabs --------------------------------------------------------
        self.render_tabs(ui, &pal);

        // ---- Find / Replace ---------------------------------------------
        if self.find.open {
            self.render_find_bar(ui, &pal, &ctx);
        }

        // ---- Code editor -------------------------------------------------
        let Some(active) = self.active_tab else {
            return;
        };
        if active >= self.open_files.len() {
            self.active_tab = Some(self.open_files.len() - 1);
            return;
        }
        let match_query = self.find.query.clone();
        let match_case = self.find.match_case;
        let whole_word = self.find.whole_word;
        let find_open = self.find.open;
        let active_index = self.find.active_index;
        let matches: Vec<(usize, usize)> = if find_open && !match_query.is_empty() {
            editor::find_matches(
                &self.open_files[active].content,
                &match_query,
                match_case,
                whole_word,
            )
        } else {
            Vec::new()
        };
        let active_match = active_index.filter(|i| *i < matches.len());
        let font_size = self.settings.editor_font_size;
        let show_numbers = self.settings.line_numbers;
        let diagnostics = self.output.diagnostics.clone();
        editor::code_editor(
            ui,
            &mut self.open_files[active],
            &pal,
            font_size,
            show_numbers,
            &diagnostics,
            &matches,
            active_match,
        );

        // The editor grabs focus for "go to" requests; if the request came
        // from the find bar, hand focus back to the find query field.
        if self.find.open && self.find.focus_query {
            ctx.memory_mut(|m| m.request_focus(Id::unique("find-query")));
            self.find.focus_query = false;
        }
    }

    fn render_tabs(&mut self, ui: &mut Ui, pal: &Palette) {
        let ctx = ui.ctx().clone();
        let tabs: Vec<TabInfo> = self
            .open_files
            .iter()
            .enumerate()
            .map(|(i, f)| TabInfo {
                index: i,
                name: f.file_name(),
                dirty: f.is_dirty(),
            })
            .collect();
        let active = self.active_tab;
        let strip_h = 38.0;
        let avail_w = ui.available_width();
        let (strip_rect, _) = ui.allocate_exact_size(vec2(avail_w, strip_h), Sense::hover());
        let painter = ui.painter_at(strip_rect);
        painter.rect_filled(strip_rect, CornerRadius::ZERO, pal.tabbar_bg);
        painter.hline(
            strip_rect.x_range(),
            strip_rect.bottom() - 0.5,
            Stroke::new(1.0, pal.border),
        );

        // Measure preferred widths, then shrink gracefully when there are many tabs.
        let name_font = semibold(13.0);
        let preferred: Vec<f32> = tabs
            .iter()
            .map(|t| {
                let w = painter
                    .layout_no_wrap(t.name.clone(), name_font.clone(), pal.text)
                    .size()
                    .x;
                (w + 74.0).clamp(132.0, 250.0)
            })
            .collect();
        let total: f32 = preferred.iter().sum();
        let widths: Vec<f32> = if total > avail_w && !tabs.is_empty() {
            let each = (avail_w / tabs.len() as f32).max(86.0);
            tabs.iter().map(|_| each.min(250.0)).collect()
        } else {
            preferred
        };

        let mut x = strip_rect.left();
        let mut select: Option<usize> = None;
        let mut close: Option<usize> = None;
        let mut auto_format: Option<usize> = None;

        for (tab, w) in tabs.iter().zip(widths.iter()) {
            let tab_rect = Rect::from_min_size(pos2(x, strip_rect.top()), vec2(*w, strip_h));
            x += *w;
            if tab_rect.left() > strip_rect.right() {
                break;
            }
            let resp = ui.interact(
                tab_rect,
                Id::unique(("editor-tab", tab.index)),
                Sense::click(),
            );
            let is_active = active == Some(tab.index);
            let tp = painter.with_clip_rect(tab_rect.intersect(strip_rect));
            let bg = if is_active {
                pal.tab_active_bg
            } else if resp.hovered() {
                pal.tab_hover_bg
            } else {
                pal.tabbar_bg
            };
            tp.rect_filled(tab_rect, CornerRadius::ZERO, bg);
            if is_active {
                tp.rect_filled(
                    Rect::from_min_max(
                        tab_rect.left_top(),
                        pos2(tab_rect.right(), tab_rect.top() + 2.5),
                    ),
                    CornerRadius::ZERO,
                    pal.accent,
                );
            } else {
                tp.vline(
                    tab_rect.right() - 0.5,
                    tab_rect.y_range(),
                    Stroke::new(1.0, pal.border),
                );
            }
            let fg = if is_active {
                pal.tab_active_fg
            } else {
                pal.tab_inactive_fg
            };
            let icon_rect = Rect::from_center_size(
                pos2(tab_rect.left() + 17.0, tab_rect.center().y),
                vec2(15.0, 15.0),
            );
            paint_icon(
                &tp,
                icon_rect,
                file_icon_for(&tab.name),
                if is_active {
                    pal.accent
                } else {
                    pal.text_muted
                },
                1.7,
            );

            let close_rect = Rect::from_center_size(
                pos2(tab_rect.right() - 15.0, tab_rect.center().y),
                vec2(20.0, 20.0),
            );
            let close_resp = ui.interact(
                close_rect,
                Id::unique(("editor-tab-close", tab.index)),
                Sense::click(),
            );
            let text_left = tab_rect.left() + 31.0;
            let text_right = close_rect.left() - if tab.dirty { 10.0 } else { 2.0 };
            let max_chars = (((text_right - text_left).max(12.0)) / 7.4) as usize;
            let display_name = truncate(&tab.name, max_chars.max(3));
            tp.text(
                pos2(text_left, tab_rect.center().y),
                Align2::LEFT_CENTER,
                display_name,
                name_font.clone(),
                fg,
            );
            if tab.dirty {
                tp.circle_filled(
                    pos2(close_rect.left() - 5.0, tab_rect.center().y),
                    3.2,
                    pal.accent,
                );
            }
            if close_resp.hovered() {
                tp.rect_filled(close_rect, CornerRadius::same(4), pal.hover_bg);
            }
            let close_color = if close_resp.hovered() {
                pal.text
            } else {
                fg.gamma_multiply(0.75)
            };
            paint_icon(
                &tp,
                Rect::from_center_size(close_rect.center(), vec2(11.0, 11.0)),
                Icon::Close,
                close_color,
                2.0,
            );

            if close_resp.clicked() {
                close = Some(tab.index);
            } else if resp.clicked() {
                select = Some(tab.index);
            } else if resp.middle_clicked() {
                close = Some(tab.index);
            }

            // Context menu
            let mut menu_close = false;
            let mut menu_close_others = false;
            let mut menu_close_saved = false;
            let mut menu_format = false;
            let mut menu_copy_path = false;
            let mut menu_show_folder = false;
            let _ = resp.context_menu(|ui| {
                ui.set_min_width(190.0);
                if ui.button("Close").clicked() {
                    menu_close = true;
                    ui.close();
                }
                if ui.button("Close Other Tabs").clicked() {
                    menu_close_others = true;
                    ui.close();
                }
                if ui.button("Close Saved Tabs").clicked() {
                    menu_close_saved = true;
                    ui.close();
                }
                ui.separator();
                if ui.button("Copy Path").clicked() {
                    menu_copy_path = true;
                    ui.close();
                }
                if ui.button("Show in Folder").clicked() {
                    menu_show_folder = true;
                    ui.close();
                }
                ui.separator();
                if ui.button("Auto Format").clicked() {
                    menu_format = true;
                    ui.close();
                }
            });
            if menu_close {
                close = Some(tab.index);
            }
            if menu_close_others {
                // Keep this tab, dirty tabs, and the active tab.
                let keep_path = self.open_files.get(tab.index).map(|f| f.path.clone());
                let active_path = self.active_file().map(|f| f.path.clone());
                let old_active = self.active_tab;
                let mut new_files = Vec::new();
                for (i, f) in self.open_files.drain(..).enumerate() {
                    let keep = i == tab.index
                        || Some(i) == old_active
                        || f.is_dirty()
                        || Some(&f.path) == keep_path.as_ref();
                    if keep {
                        new_files.push(f);
                    }
                }
                self.open_files = new_files;
                self.active_tab = active_path
                    .and_then(|p| self.open_files.iter().position(|f| f.path == p))
                    .or_else(|| {
                        keep_path.and_then(|p| self.open_files.iter().position(|f| f.path == p))
                    })
                    .or(if self.open_files.is_empty() {
                        None
                    } else {
                        Some(0)
                    });
            }
            if menu_close_saved {
                let current_path = self.active_file().map(|f| f.path.clone());
                self.open_files.retain(|f| f.is_dirty());
                self.active_tab = current_path
                    .and_then(|p| self.open_files.iter().position(|f| f.path == p))
                    .or(if self.open_files.is_empty() {
                        None
                    } else {
                        Some(0)
                    });
            }
            if menu_copy_path {
                if let Some(file) = self.open_files.get(tab.index) {
                    ctx.copy_text(file.path.to_string_lossy().into_owned());
                }
            }
            if menu_show_folder {
                if let Some(file) = self.open_files.get(tab.index) {
                    if let Some(parent) = file.path.parent() {
                        let _ = open::that(parent);
                    }
                }
            }
            if menu_format {
                auto_format = Some(tab.index);
            }
        }

        if let Some(i) = select {
            self.active_tab = Some(i);
            self.find.active_index = None;
        }
        if let Some(i) = close {
            self.request_action(PendingAction::CloseTab(i), &ctx);
        }
        if let Some(i) = auto_format {
            if i < self.open_files.len() {
                self.active_tab = Some(i);
                self.auto_format_active(&ctx);
            }
        }
    }

    fn render_find_bar(&mut self, ui: &mut Ui, pal: &Palette, ctx: &egui::Context) {
        let total_height = if self.find.show_replace { 76.0 } else { 40.0 };
        let avail_w = ui.available_width();
        let (bar_rect, _) = ui.allocate_exact_size(vec2(avail_w, total_height), Sense::hover());
        let painter = ui.painter_at(bar_rect);
        painter.rect_filled(bar_rect, CornerRadius::ZERO, pal.panel_bg);
        painter.hline(
            bar_rect.x_range(),
            bar_rect.bottom() - 0.5,
            Stroke::new(1.0, pal.border),
        );

        let file_content = self
            .active_file()
            .map(|f| f.content.clone())
            .unwrap_or_default();
        let matches = if self.find.query.is_empty() {
            Vec::new()
        } else {
            editor::find_matches(
                &file_content,
                &self.find.query,
                self.find.match_case,
                self.find.whole_word,
            )
        };
        let mut changed = false;
        let mut next_pressed = false;
        let mut prev_pressed = false;
        let mut close_pressed = false;

        {
            let row_rect = Rect::from_min_size(
                pos2(bar_rect.left() + 10.0, bar_rect.top() + 5.0),
                vec2((bar_rect.width() - 20.0).max(40.0), 30.0),
            );
            let mut row_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(row_rect)
                    .layout(Layout::left_to_right(Align::Center)),
            );
            row_ui.set_clip_rect(bar_rect.intersect(ui.clip_rect()));
            row_ui.spacing_mut().item_spacing.x = 6.0;

            let field_w = ((bar_rect.width() * 0.34) - 16.0).clamp(130.0, 300.0);
            let resp = row_ui.add(
                TextEdit::singleline(&mut self.find.query)
                    .id(Id::unique("find-query"))
                    .frame(egui::Frame::NONE)
                    .desired_width(field_w)
                    .hint_text(RichText::new("Find").font(font(13.0)).color(pal.text_faint))
                    .text_color(pal.text)
                    .margin(Margin::symmetric(8, 5))
                    .background_color(pal.input_bg),
            );
            if resp.changed() {
                changed = true;
                self.find.active_index = None;
            }
            // A single-line TextEdit surrenders focus when Enter is pressed,
            // so detect Enter via lost_focus() rather than has_focus().
            if resp.lost_focus() && row_ui.input(|i| i.key_pressed(Key::Enter)) {
                if row_ui.input(|i| i.modifiers.shift) {
                    prev_pressed = true;
                } else {
                    next_pressed = true;
                }
            }
            if resp.has_focus() && row_ui.input(|i| i.key_pressed(Key::Escape)) {
                close_pressed = true;
            }
            if chip(&mut row_ui, pal, "Aa", self.find.match_case)
                .on_hover_text("Match case")
                .clicked()
            {
                self.find.match_case = !self.find.match_case;
                changed = true;
            }
            if chip(&mut row_ui, pal, "|ab|", self.find.whole_word)
                .on_hover_text("Match whole word")
                .clicked()
            {
                self.find.whole_word = !self.find.whole_word;
                changed = true;
            }
            if chip(&mut row_ui, pal, "Replace", self.find.show_replace).clicked() {
                self.find.show_replace = !self.find.show_replace;
            }
            let count_text = if self.find.query.is_empty() {
                String::new()
            } else if matches.is_empty() {
                "No results".to_owned()
            } else {
                match self.find.active_index.filter(|i| *i < matches.len()) {
                    Some(i) => format!("{} of {}", i + 1, matches.len()),
                    None => format!(
                        "{} match{}",
                        matches.len(),
                        if matches.len() == 1 { "" } else { "es" }
                    ),
                }
            };
            row_ui.label(RichText::new(count_text).font(semibold(12.0)).color(
                if matches.is_empty() && !self.find.query.is_empty() {
                    pal.error
                } else {
                    pal.text_muted
                },
            ));
            if icon_button(
                &mut row_ui,
                pal,
                Icon::ChevronUp,
                "Previous match (Shift+Enter)",
                !matches.is_empty(),
                26.0,
            )
            .clicked()
            {
                prev_pressed = true;
            }
            if icon_button(
                &mut row_ui,
                pal,
                Icon::ChevronDown,
                "Next match (Enter)",
                !matches.is_empty(),
                26.0,
            )
            .clicked()
            {
                next_pressed = true;
            }
            row_ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if icon_button(ui, pal, Icon::Close, "Close find", true, 26.0).clicked() {
                    close_pressed = true;
                }
            });
        }

        if self.find.show_replace {
            let mut replace_pressed = false;
            let mut replace_all_pressed = false;
            {
                let row_rect = Rect::from_min_size(
                    pos2(bar_rect.left() + 10.0, bar_rect.top() + 40.0),
                    vec2((bar_rect.width() - 20.0).max(40.0), 30.0),
                );
                let mut row_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(row_rect)
                        .layout(Layout::left_to_right(Align::Center)),
                );
                row_ui.set_clip_rect(bar_rect.intersect(ui.clip_rect()));
                row_ui.spacing_mut().item_spacing.x = 6.0;
                let field_w = ((bar_rect.width() * 0.34) - 16.0).clamp(130.0, 300.0);
                let resp = row_ui.add(
                    TextEdit::singleline(&mut self.find.replace)
                        .id(Id::unique("find-replace"))
                        .frame(egui::Frame::NONE)
                        .desired_width(field_w)
                        .hint_text(
                            RichText::new("Replace")
                                .font(font(13.0))
                                .color(pal.text_faint),
                        )
                        .text_color(pal.text)
                        .margin(Margin::symmetric(8, 5))
                        .background_color(pal.input_bg),
                );
                if resp.lost_focus() && row_ui.input(|i| i.key_pressed(Key::Enter)) {
                    replace_pressed = true;
                }
                if icon_text_button(
                    &mut row_ui,
                    pal,
                    Icon::Redo,
                    "Replace",
                    ButtonKind::Secondary,
                    !matches.is_empty(),
                    0.0,
                )
                .clicked()
                {
                    replace_pressed = true;
                }
                if icon_text_button(
                    &mut row_ui,
                    pal,
                    Icon::SelectAll,
                    "Replace All",
                    ButtonKind::Outline,
                    !matches.is_empty(),
                    0.0,
                )
                .clicked()
                {
                    replace_all_pressed = true;
                }
            }
            if replace_pressed {
                self.replace_current(ctx);
            }
            if replace_all_pressed {
                self.replace_all_find(ctx);
            }
        }

        if changed {
            self.find.active_index = None;
        }
        if next_pressed {
            self.find_step(true, ctx);
            // Keep focus in the find field so Enter can step through matches.
            self.find.focus_query = true;
        }
        if prev_pressed {
            self.find_step(false, ctx);
            self.find.focus_query = true;
        }
        if close_pressed {
            self.close_find();
        }
    }

    fn render_no_open_files(&mut self, ui: &mut Ui, pal: &Palette) {
        let ctx = ui.ctx().clone();
        let pal = pal.clone();
        let rect = ui.available_rect_before_wrap();
        ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
            ui.set_clip_rect(rect.intersect(ui.clip_rect()));
            ui.vertical_centered(|ui| {
                ui.add_space((ui.available_height() * 0.24).max(20.0));
                let (r, _) = ui.allocate_exact_size(vec2(56.0, 56.0), Sense::hover());
                ui.painter().circle_filled(r.center(), 28.0, pal.hover_bg);
                paint_icon(
                    ui.painter(),
                    Rect::from_center_size(r.center(), vec2(28.0, 28.0)),
                    Icon::Sketch,
                    pal.accent,
                    1.8,
                );
                ui.add_space(10.0);
                ui.label(RichText::new("No file open").font(semibold(18.0)).color(pal.text));
                ui.label(
                    RichText::new("All editor tabs are closed. Reopen the main sketch file or pick a sketch from the Sketchbook.")
                        .font(font(13.0))
                        .color(pal.text_muted),
                );
                ui.add_space(12.0);
                let mut reopen = false;
                let mut show_book = false;
                ui.horizontal(|ui| {
                    let total_w = 330.0;
                    ui.add_space(((ui.available_width() - total_w) / 2.0).max(0.0));
                    if icon_text_button(ui, &pal, Icon::File, "Reopen Main File", ButtonKind::Primary, true, 0.0).clicked() {
                        reopen = true;
                    }
                    if icon_text_button(ui, &pal, Icon::Folder, "Sketchbook", ButtonKind::Outline, true, 0.0).clicked() {
                        show_book = true;
                    }
                });
                if reopen {
                    if let Some(sketch) = self.sketch.clone() {
                        self.open_file_tab(&sketch.main_file);
                    }
                }
                if show_book {
                    self.show_sidebar_view(SidebarView::Sketchbook, &ctx);
                }
            });
        });
    }

    fn render_welcome(&mut self, ui: &mut Ui, pal: &Palette) {
        let ctx = ui.ctx().clone();
        let pal = pal.clone();
        let max_w = 840.0f32.min((ui.available_width() - 48.0).max(320.0));

        // Snapshot data read inside the scroll closure.
        let cli_missing = self.cli.is_none() || self.cli_version.is_none();
        let cli_msg = self.cli_missing_message();
        let cli_version = self.cli_version.clone();
        let cli_path = self.cli.as_ref().map(|c| c.path().to_path_buf());
        let recents: Vec<String> = self
            .settings
            .recent_sketches
            .iter()
            .take(7)
            .cloned()
            .collect();
        let mut example_items: Vec<(String, PathBuf)> = Vec::new();
        for group in self
            .examples
            .builtin
            .iter()
            .chain(self.examples.platform_libraries.iter())
            .chain(self.examples.user_libraries.iter())
        {
            for ex in group.flat_examples() {
                example_items.push((ex.name.clone(), ex.dir.clone()));
            }
        }
        example_items.truncate(7);

        let mut new_clicked = false;
        let mut open_clicked = false;
        let mut boards_clicked = false;
        let mut libs_clicked = false;
        let mut prefs_clicked = false;
        let mut guide_clicked = false;
        let mut recent_clicked: Option<PathBuf> = None;
        let mut example_clicked: Option<PathBuf> = None;

        ScrollArea::vertical()
            .id_salt("welcome-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(18.0);
                let side = ((ui.available_width() - max_w) / 2.0).max(16.0);
                ui.horizontal(|ui| {
                    ui.add_space(side);
                    ui.vertical(|ui| {
                        ui.set_width(max_w);

                        // ---- Hero ------------------------------------------------
                        ui.vertical_centered(|ui| {
                            let (logo_rect, _) =
                                ui.allocate_exact_size(vec2(96.0, 96.0), Sense::hover());
                            paint_duino_logo(ui.painter(), logo_rect.shrink(6.0), pal.accent);
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new("Duino Ride")
                                    .font(bold(30.0))
                                    .color(pal.text),
                            );
                            ui.label(
                                RichText::new("A native Rust IDE for Arduino-compatible boards")
                                    .font(font(14.5))
                                    .color(pal.text_muted),
                            );
                            if let Some(v) = &cli_version {
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new(format!("Toolchain CLI {v} connected"))
                                        .font(semibold(12.0))
                                        .color(pal.success),
                                );
                            }
                        });
                        ui.add_space(16.0);

                        // ---- CLI setup banner -------------------------------------
                        if cli_missing {
                            Frame::NONE
                                .fill(pal.warning_bg)
                                .stroke(Stroke::new(1.0, pal.warning.gamma_multiply(0.55)))
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(Margin::same(14))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.label(
                                        RichText::new("Connect the Arduino CLI toolchain to compile and upload")
                                            .font(semibold(14.5))
                                            .color(pal.text),
                                    );
                                    ui.add_space(3.0);
                                    ui.label(
                                        RichText::new(&cli_msg)
                                            .font(font(13.0))
                                            .color(pal.text_muted),
                                    );
                                    ui.add_space(8.0);
                                    ui.horizontal(|ui| {
                                        if icon_text_button(
                                            ui,
                                            &pal,
                                            Icon::Settings,
                                            "Open Preferences",
                                            ButtonKind::Primary,
                                            true,
                                            0.0,
                                        )
                                        .clicked()
                                        {
                                            prefs_clicked = true;
                                        }
                                        if icon_text_button(
                                            ui,
                                            &pal,
                                            Icon::External,
                                            "Installation Guide",
                                            ButtonKind::Outline,
                                            true,
                                            0.0,
                                        )
                                        .clicked()
                                        {
                                            guide_clicked = true;
                                        }
                                    });
                                });
                            ui.add_space(16.0);
                        }

                        // ---- Quick actions ----------------------------------------
                        let gap = 12.0;
                        let card_w = ((max_w - gap * 3.0) / 4.0 - 10.0).clamp(140.0, 190.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(gap, gap);
                            if welcome_card(
                                ui,
                                &pal,
                                card_w,
                                Icon::Add,
                                "New Sketch",
                                "Start from a blank sketch with setup() and loop().",
                                "New Sketch",
                                ButtonKind::Primary,
                            ) {
                                new_clicked = true;
                            }
                            if welcome_card(
                                ui,
                                &pal,
                                card_w,
                                Icon::FolderOpen,
                                "Open Sketch",
                                "Open an existing .ino sketch from disk.",
                                "Open...",
                                ButtonKind::Outline,
                            ) {
                                open_clicked = true;
                            }
                            let boards_label = if cli_missing { "View" } else { "Manage" };
                            if welcome_card(
                                ui,
                                &pal,
                                card_w,
                                Icon::Board,
                                "Boards Manager",
                                "Install board cores and select your board and port.",
                                boards_label,
                                ButtonKind::Outline,
                            ) {
                                boards_clicked = true;
                            }
                            if welcome_card(
                                ui,
                                &pal,
                                card_w,
                                Icon::Library,
                                "Library Manager",
                                "Find and install libraries for sensors, displays and more.",
                                boards_label,
                                ButtonKind::Outline,
                            ) {
                                libs_clicked = true;
                            }
                        });
                        ui.add_space(16.0);

                        // ---- Recent + Examples -------------------------------------
                        let two_col = max_w > 560.0;
                        if two_col {
                            ui.columns(2, |cols| {
                                draw_recent_list(&mut cols[0], &pal, &recents, &mut recent_clicked);
                                draw_example_list(
                                    &mut cols[1],
                                    &pal,
                                    &example_items,
                                    &mut example_clicked,
                                );
                            });
                        } else {
                            draw_recent_list(ui, &pal, &recents, &mut recent_clicked);
                            ui.add_space(14.0);
                            draw_example_list(ui, &pal, &example_items, &mut example_clicked);
                        }
                        ui.add_space(14.0);

                        // ---- Footer -------------------------------------------------
                        ui.separator();
                        ui.add_space(8.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(10.0, 4.0);
                            if let Some(v) = &cli_version {
                                ui.label(
                                    RichText::new(format!("arduino-cli {v}"))
                                        .font(semibold(12.0))
                                        .color(pal.text_muted),
                                );
                                if let Some(p) = &cli_path {
                                    ui.label(
                                        RichText::new(p.to_string_lossy())
                                            .font(font(12.0))
                                            .color(pal.text_faint),
                                    );
                                }
                            } else {
                                ui.label(
                                    RichText::new("arduino-cli not connected")
                                        .font(font(12.0))
                                        .color(pal.text_faint),
                                );
                            }
                        });
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(format!(
                                "Sketchbook: {}",
                                self.settings.sketchbook_path().to_string_lossy()
                            ))
                            .font(font(12.0))
                            .color(pal.text_faint),
                        );
                        ui.add_space(14.0);
                    });
                });
            });

        if new_clicked {
            self.request_action(PendingAction::NewSketch, &ctx);
        }
        if open_clicked {
            self.open_sketch_dialog(&ctx);
        }
        if boards_clicked {
            self.show_sidebar_view(SidebarView::Boards, &ctx);
        }
        if libs_clicked {
            self.show_sidebar_view(SidebarView::Libraries, &ctx);
        }
        if prefs_clicked {
            self.open_preferences_dialog();
        }
        if guide_clicked {
            let _ = open::that("https://arduino.github.io/arduino-cli/latest/installation/");
        }
        if let Some(path) = recent_clicked {
            self.request_action(PendingAction::OpenSketch(path), &ctx);
        }
        if let Some(dir) = example_clicked {
            self.request_action(PendingAction::OpenExample(dir), &ctx);
        }
    }
}

fn draw_recent_list(ui: &mut Ui, pal: &Palette, recents: &[String], clicked: &mut Option<PathBuf>) {
    ui.label(
        RichText::new("RECENT SKETCHES")
            .font(semibold(11.5))
            .color(pal.text_muted),
    );
    ui.add_space(6.0);
    if recents.is_empty() {
        ui.label(
            RichText::new("Sketches you open will appear here.")
                .font(font(12.5))
                .color(pal.text_muted),
        );
        return;
    }
    for recent in recents {
        let path = PathBuf::from(recent);
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| recent.clone());
        let parent = path
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        let label = format!("{name}    {parent}");
        let resp = ui.add(
            egui::Button::new(
                RichText::new(truncate(&label, 66))
                    .font(font(12.5))
                    .color(pal.text),
            )
            .frame(false),
        );
        if resp.clicked() {
            *clicked = Some(path);
        }
        ui.add_space(0.0);
    }
}

fn draw_example_list(
    ui: &mut Ui,
    pal: &Palette,
    examples: &[(String, PathBuf)],
    clicked: &mut Option<PathBuf>,
) {
    ui.label(
        RichText::new("EXAMPLES")
            .font(semibold(11.5))
            .color(pal.text_muted),
    );
    ui.add_space(6.0);
    if examples.is_empty() {
        ui.label(
            RichText::new("Built-in examples will appear once loaded.")
                .font(font(12.5))
                .color(pal.text_muted),
        );
        return;
    }
    for (name, dir) in examples {
        let resp = ui.add(
            egui::Button::new(
                RichText::new(truncate(name, 62))
                    .font(font(12.5))
                    .color(pal.text),
            )
            .frame(false),
        );
        if resp.clicked() {
            *clicked = Some(dir.clone());
        }
    }
}

fn welcome_card(
    ui: &mut Ui,
    pal: &Palette,
    width: f32,
    icon: Icon,
    title: &str,
    description: &str,
    button_label: &str,
    kind: ButtonKind,
) -> bool {
    let mut clicked = false;
    ui.allocate_ui_with_layout(vec2(width, 176.0), Layout::top_down(Align::LEFT), |ui| {
        Frame::NONE
            .fill(pal.card_bg)
            .stroke(Stroke::new(1.0, pal.border))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::same(14))
            .show(ui, |ui| {
                ui.set_width(width - 28.0);
                ui.set_min_height(148.0);
                let (r, _) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::hover());
                ui.painter().circle_filled(r.center(), 17.0, pal.info_bg);
                paint_icon(
                    ui.painter(),
                    Rect::from_center_size(r.center(), vec2(19.0, 19.0)),
                    icon,
                    pal.accent,
                    1.8,
                );
                ui.add_space(6.0);
                ui.label(RichText::new(title).font(semibold(14.5)).color(pal.text));
                ui.add_space(1.0);
                ui.label(
                    RichText::new(description)
                        .font(font(12.0))
                        .color(pal.text_muted),
                );
                ui.add_space(8.0);
                clicked = icon_text_button(ui, pal, icon, button_label, kind, true, 0.0).clicked();
            });
    });
    clicked
}

fn file_icon_for(name: &str) -> Icon {
    let lower = name.to_lowercase();
    if lower.ends_with(".ino") || lower.ends_with(".pde") {
        Icon::Sketch
    } else if lower.ends_with(".json") {
        Icon::Settings
    } else if lower.ends_with(".h")
        || lower.ends_with(".hpp")
        || lower.ends_with(".c")
        || lower.ends_with(".cpp")
    {
        Icon::Code
    } else {
        Icon::File
    }
}

fn truncate(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        text.to_owned()
    } else if max_chars <= 1 {
        "…".to_owned()
    } else {
        let mut s: String = text.chars().take(max_chars - 1).collect();
        s.push('…');
        s
    }
}
