//! Activity bar and the Sketchbook, Boards Manager, Library Manager, Debug
//! and Search side panels.

use super::icons::{paint_icon, Icon};
use super::state::*;
use super::theme::{font, mono, semibold, Palette};
use super::widgets::{
    chip, icon_button, icon_text_button, pill, text_field, ButtonKind, InputKind,
};
use super::ArduinoRideApp;
use crate::model::{compare_versions, CorePlatform, Library};
use crate::sketches::SketchTreeNode;
use eframe::egui::{
    self, pos2, vec2, Align, Align2, CornerRadius, CursorIcon, Frame, Layout, Margin, Rect,
    RichText, ScrollArea, Sense, Stroke, Ui,
};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

enum TreeAction {
    Open(PathBuf),
    Toggle(PathBuf),
    DeleteSketch(PathBuf),
}

enum CoreAction {
    Install {
        spec: String,
        base_id: String,
        name: String,
    },
    Remove {
        id: String,
        name: String,
    },
}

enum LibAction {
    Install {
        name: String,
        version: Option<String>,
    },
    Remove {
        name: String,
    },
}

impl ArduinoRideApp {
    // ==================================================================
    // Activity bar
    // ==================================================================

    pub fn render_activity_bar(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let pal = self.palette.clone();
        let rect = ui.max_rect();
        ui.painter()
            .rect_filled(rect, CornerRadius::ZERO, pal.activity_bg);
        let (_, bg_rect) = ui.allocate_exact_size(vec2(rect.width(), 1.0), Sense::hover());
        let _ = bg_rect;
        ui.add_space(4.0);

        let mut pending_view: Option<SidebarView> = None;
        for view in SidebarView::ALL {
            let icon = match view {
                SidebarView::Sketchbook => Icon::Folder,
                SidebarView::Boards => Icon::Board,
                SidebarView::Libraries => Icon::Library,
                SidebarView::Debug => Icon::Bug,
                SidebarView::Search => Icon::Search,
            };
            let selected = self.sidebar_open && self.sidebar_view == view;
            let w = ui.available_width();
            let (r, _) = ui.allocate_exact_size(vec2(w, 48.0), Sense::hover());
            let resp = ui.interact(
                r,
                ui.scope_id().with(("activity", view.id())),
                Sense::click(),
            );
            let painter = ui.painter_at(r);
            if resp.hovered() {
                painter.rect_filled(
                    r.shrink2(vec2(4.0, 3.0)),
                    CornerRadius::same(6),
                    pal.hover_bg,
                );
            }
            if selected {
                let bar = Rect::from_min_max(
                    pos2(r.left(), r.top() + 7.0),
                    pos2(r.left() + 3.0, r.bottom() - 7.0),
                );
                painter.rect_filled(bar, CornerRadius::same(2), pal.activity_active);
                painter.rect_filled(
                    r.shrink2(vec2(4.0, 3.0)),
                    CornerRadius::same(6),
                    pal.selected_bg.gamma_multiply(0.7),
                );
            }
            let color = if selected {
                pal.activity_active
            } else if resp.hovered() {
                pal.text
            } else {
                pal.activity_fg
                    .gamma_multiply(if pal.dark { 0.78 } else { 0.88 })
            };
            let icon_rect = Rect::from_center_size(r.center(), vec2(24.0, 24.0));
            paint_icon(&painter, icon_rect, icon, color, 1.85);
            let resp = resp
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(view.title());
            if resp.clicked() {
                pending_view = Some(view);
            }
            ui.add_space(2.0);
        }

        // Settings gear pinned to the bottom of the activity bar.
        let remaining = ui.available_height();
        if remaining > 56.0 {
            ui.add_space(remaining - 52.0);
        }
        let w = ui.available_width();
        let (r, _) = ui.allocate_exact_size(vec2(w, 44.0), Sense::hover());
        let resp = ui.interact(r, ui.scope_id().with("activity-settings"), Sense::click());
        let painter = ui.painter_at(r);
        if resp.hovered() {
            painter.rect_filled(
                r.shrink2(vec2(4.0, 3.0)),
                CornerRadius::same(6),
                pal.hover_bg,
            );
        }
        paint_icon(
            &painter,
            Rect::from_center_size(r.center(), vec2(21.0, 21.0)),
            Icon::Settings,
            if resp.hovered() {
                pal.text
            } else {
                pal.activity_fg.gamma_multiply(0.8)
            },
            1.8,
        );
        if resp.on_hover_text("Preferences (Ctrl+,)").clicked() {
            self.open_preferences_dialog();
        }

        if let Some(view) = pending_view {
            self.show_sidebar_view(view, &ctx);
        }
    }

    // ==================================================================
    // Sidebar container
    // ==================================================================

    pub fn render_sidebar(&mut self, ui: &mut Ui) {
        let full = ui.available_size();
        ui.set_min_size(full);
        let pal = self.palette.clone();
        let rect = ui.max_rect();
        ui.painter()
            .rect_filled(rect, CornerRadius::ZERO, pal.side_bg);
        ui.painter().line_segment(
            [rect.right_top(), rect.right_bottom()],
            Stroke::new(1.0, pal.border),
        );
        match self.sidebar_view {
            SidebarView::Sketchbook => self.render_sketchbook_panel(ui, &pal),
            SidebarView::Boards => self.render_boards_panel(ui, &pal),
            SidebarView::Libraries => self.render_library_panel(ui, &pal),
            SidebarView::Debug => self.render_debug_panel(ui, &pal),
            SidebarView::Search => self.render_search_panel(ui, &pal),
        }
    }

    fn panel_header(
        &mut self,
        ui: &mut Ui,
        pal: &Palette,
        title: &str,
        right: impl FnOnce(&mut Ui, &mut Self),
    ) {
        Frame::NONE
            .inner_margin(Margin {
                left: 14,
                right: 8,
                top: 10,
                bottom: 6,
            })
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(title)
                            .font(semibold(11.5))
                            .color(pal.text_muted),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        right(ui, self);
                    });
                });
            });
    }

    // ==================================================================
    // Sketchbook
    // ==================================================================

    fn render_sketchbook_panel(&mut self, ui: &mut Ui, pal: &Palette) {
        let ctx = ui.ctx().clone();
        let pal = pal.clone();
        self.panel_header(ui, &pal, "SKETCHBOOK", |ui, app| {
            if icon_button(ui, &pal, Icon::Refresh, "Refresh sketchbook", true, 26.0).clicked() {
                app.refresh_tree();
            }
            if icon_button(ui, &pal, Icon::Add, "New Sketch (Ctrl+N)", true, 26.0).clicked() {
                app.request_action(PendingAction::NewSketch, &ctx);
            }
        });

        // Root row
        Frame::NONE
            .inner_margin(Margin {
                left: 12,
                right: 8,
                top: 2,
                bottom: 6,
            })
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                    paint_icon(ui.painter(), r, Icon::FolderOpen, pal.accent, 1.8);
                    let name = self.tree.name.clone();
                    ui.label(
                        RichText::new("Sketchbook")
                            .font(semibold(13.5))
                            .color(pal.text),
                    );
                    let _ = name;
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if icon_button(
                            ui,
                            &pal,
                            Icon::FolderOpen,
                            "Open sketchbook folder",
                            true,
                            24.0,
                        )
                        .clicked()
                        {
                            let _ = open::that(self.settings.sketchbook_path());
                        }
                    });
                });
            });

        let root = self.tree.clone();
        let selected_dir = self.sketch.as_ref().map(|s| s.dir.clone());
        let mut actions: Vec<TreeAction> = Vec::new();
        ScrollArea::vertical()
            .id_salt("sketchbook-tree-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                paint_tree(
                    ui,
                    &root,
                    0,
                    &self.expanded,
                    selected_dir.as_deref(),
                    &pal,
                    &mut actions,
                );
                if root.children.is_empty() {
                    ui.add_space(18.0);
                    ui.vertical_centered(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::hover());
                        ui.painter().circle_filled(r.center(), 16.0, pal.hover_bg);
                        paint_icon(
                            ui.painter(),
                            Rect::from_center_size(r.center(), vec2(18.0, 18.0)),
                            Icon::Sketch,
                            pal.text_muted,
                            1.8,
                        );
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new("No sketches yet")
                                .font(semibold(13.0))
                                .color(pal.text),
                        );
                        ui.label(
                            RichText::new("Create a new sketch to get started.")
                                .font(font(12.0))
                                .color(pal.text_muted),
                        );
                        ui.add_space(8.0);
                        if icon_text_button(
                            ui,
                            &pal,
                            Icon::Add,
                            "New Sketch",
                            ButtonKind::Secondary,
                            true,
                            0.0,
                        )
                        .clicked()
                        {
                            actions.push(TreeAction::Open(PathBuf::new()));
                            // handled below via the special empty path marker
                        }
                    });
                }
                ui.add_space(8.0);
            });

        for action in actions {
            match action {
                TreeAction::Open(path) if path.as_os_str().is_empty() => {
                    self.request_action(PendingAction::NewSketch, &ctx);
                }
                TreeAction::Open(path) => {
                    if self.sketch.as_ref().map(|s| s.dir == path).unwrap_or(false) {
                        // Already open: just focus the editor.
                        continue;
                    }
                    self.request_action(PendingAction::OpenSketch(path), &ctx);
                }
                TreeAction::Toggle(path) => {
                    if !self.expanded.remove(&path) {
                        self.expanded.insert(path);
                    }
                }
                TreeAction::DeleteSketch(path) => {
                    let name = path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    self.dialog = Some(Dialog::Confirm {
                        title: "Delete Sketch".to_owned(),
                        message: format!(
                            "Delete the sketch `{name}` and all of its files?\n\nThis action cannot be undone."
                        ),
                        confirm_label: "Delete".to_owned(),
                        danger: true,
                        action: ConfirmAction::DeleteSketch(path),
                    });
                }
            }
        }
    }

    // ==================================================================
    // Boards Manager
    // ==================================================================

    fn render_boards_panel(&mut self, ui: &mut Ui, pal: &Palette) {
        let ctx = ui.ctx().clone();
        let pal = pal.clone();
        self.panel_header(ui, &pal, "BOARDS MANAGER", |ui, app| {
            let loading = app.cores.loading;
            if icon_button(ui, &pal, Icon::Refresh, "Refresh boards", !loading, 26.0).clicked() {
                app.refresh_cores(&ctx);
            }
        });

        // Search + filters
        Frame::NONE
            .inner_margin(Margin {
                left: 12,
                right: 12,
                top: 0,
                bottom: 6,
            })
            .show(ui, |ui| {
                let width = ui.available_width();
                text_field(
                    ui,
                    &pal,
                    "boards-search",
                    &mut self.cores.query,
                    "Filter your search...",
                    width,
                    InputKind::Search,
                );
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if chip(ui, &pal, "All", !self.cores.only_installed).clicked() {
                        self.cores.only_installed = false;
                    }
                    if chip(ui, &pal, "Installed", self.cores.only_installed).clicked() {
                        self.cores.only_installed = true;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let count = self.filtered_cores().len();
                        ui.label(
                            RichText::new(format!("{count}"))
                                .font(font(12.0))
                                .color(pal.text_muted),
                        );
                    });
                });
            });

        if self.cli.is_none() {
            self.render_cli_missing(ui, &pal);
            return;
        }

        if let Some(err) = &self.cores.error {
            Frame::NONE
                .inner_margin(Margin::symmetric(12, 6))
                .show(ui, |ui| {
                    let err = err.clone();
                    self.error_banner(ui, &pal, &err);
                });
        }

        if self.cores.loading && self.cores.available.is_empty() {
            ui.add_space(24.0);
            ui.vertical_centered(|ui| {
                ui.spinner();
                ui.add_space(6.0);
                ui.label(
                    RichText::new("Loading boards...")
                        .font(font(13.0))
                        .color(pal.text_muted),
                );
            });
            return;
        }
        if !self.cores.loaded && !self.cores.loading {
            self.ensure_cores_loaded(&ctx);
        }

        let shown = self.filtered_cores();
        if shown.is_empty() && self.cores.loaded {
            ui.add_space(24.0);
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new("No boards found")
                        .font(semibold(13.0))
                        .color(pal.text),
                );
                ui.label(
                    RichText::new("Try a different search or update the indexes.")
                        .font(font(12.0))
                        .color(pal.text_muted),
                );
            });
            return;
        }

        let mut selected_versions = self.cores.selected_versions.clone();
        let busy = &self.busy;
        let mut pending: Option<CoreAction> = None;
        ScrollArea::vertical()
            .id_salt("boards-list-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                for core in &shown {
                    draw_core_card(ui, &pal, core, &mut selected_versions, busy, &mut pending);
                }
                ui.add_space(10.0);
            });
        self.cores.selected_versions = selected_versions;
        match pending {
            Some(CoreAction::Install {
                spec,
                base_id,
                name,
            }) => {
                self.install_core(spec, base_id, name, &ctx);
            }
            Some(CoreAction::Remove { id, name }) => {
                self.remove_core(id, name, &ctx);
            }
            None => {}
        }
    }

    fn filtered_cores(&self) -> Vec<CorePlatform> {
        let q = self.cores.query.trim().to_lowercase();
        let mut shown: Vec<CorePlatform> = self
            .cores
            .available
            .iter()
            .filter(|c| {
                if self.cores.only_installed && c.installed_version.is_none() {
                    return false;
                }
                if q.is_empty() {
                    return true;
                }
                c.id.to_lowercase().contains(&q)
                    || c.name.to_lowercase().contains(&q)
                    || c.maintainer.to_lowercase().contains(&q)
                    || c.boards.iter().any(|b| b.to_lowercase().contains(&q))
            })
            .cloned()
            .collect();
        shown.sort_by(|a, b| {
            let a_inst = a.installed_version.is_some();
            let b_inst = b.installed_version.is_some();
            b_inst
                .cmp(&a_inst)
                .then_with(|| b.has_update().cmp(&a.has_update()))
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        shown
    }

    // ==================================================================
    // Library Manager
    // ==================================================================

    fn render_library_panel(&mut self, ui: &mut Ui, pal: &Palette) {
        let ctx = ui.ctx().clone();
        let pal = pal.clone();
        self.panel_header(ui, &pal, "LIBRARY MANAGER", |ui, app| {
            if icon_button(
                ui,
                &pal,
                Icon::Refresh,
                "Refresh installed libraries",
                true,
                26.0,
            )
            .clicked()
            {
                app.refresh_installed_libraries(&ctx);
                if !app.libraries.query.trim().is_empty() {
                    let q = app.libraries.query.trim().to_owned();
                    app.trigger_library_search(q, &ctx);
                }
            }
        });

        let mut do_search_now = false;
        let mut query_changed = false;
        Frame::NONE
            .inner_margin(Margin {
                left: 12,
                right: 12,
                top: 0,
                bottom: 6,
            })
            .show(ui, |ui| {
                let width = ui.available_width();
                let resp = text_field(
                    ui,
                    &pal,
                    "library-search",
                    &mut self.libraries.query,
                    "Filter your search...",
                    width,
                    InputKind::Search,
                );
                query_changed = resp.changed();
                if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    do_search_now = true;
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if chip(ui, &pal, "All", !self.libraries.only_installed).clicked() {
                        self.libraries.only_installed = false;
                    }
                    if chip(ui, &pal, "Installed", self.libraries.only_installed).clicked() {
                        self.libraries.only_installed = true;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let q = self.libraries.query.trim();
                        let is_search = !q.is_empty();
                        let count = if is_search {
                            self.libraries.results.len()
                        } else {
                            self.libraries.installed.len()
                        };
                        let label = if is_search {
                            format!("{count} result{}", if count == 1 { "" } else { "s" })
                        } else {
                            format!("{count} installed")
                        };
                        ui.label(RichText::new(label).font(font(12.0)).color(pal.text_muted));
                    });
                });
            });

        if self.cli.is_none() {
            self.render_cli_missing(ui, &pal);
            return;
        }

        if query_changed {
            if self.libraries.query.trim().is_empty() {
                self.libraries.pending_since = None;
                self.libraries.search_token += 1;
                self.libraries.loading_search = false;
                self.libraries.results.clear();
                self.libraries.last_search_query.clear();
            } else {
                self.libraries.pending_since = Some(std::time::Instant::now());
            }
        }
        if do_search_now {
            let q = self.libraries.query.trim().to_owned();
            self.trigger_library_search(q, &ctx);
        }

        if let Some(err) = &self.libraries.error {
            let err = err.clone();
            Frame::NONE
                .inner_margin(Margin::symmetric(12, 6))
                .show(ui, |ui| {
                    self.error_banner(ui, &pal, &err);
                });
        }

        let query = self.libraries.query.trim().to_owned();
        let searching = !query.is_empty();
        if !searching {
            // ---------- Installed libraries view --------------------------
            if self.libraries.loading_installed && !self.libraries.loaded {
                ui.add_space(24.0);
                ui.vertical_centered(|ui| {
                    ui.spinner();
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("Loading installed libraries...")
                            .font(font(13.0))
                            .color(pal.text_muted),
                    );
                });
                return;
            }
            if !self.libraries.loaded && !self.libraries.loading_installed {
                self.refresh_installed_libraries(&ctx);
            }
            let mut installed = self.libraries.installed.clone();
            installed.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
            if installed.is_empty() {
                ui.add_space(24.0);
                ui.vertical_centered(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::hover());
                    ui.painter().circle_filled(r.center(), 16.0, pal.hover_bg);
                    paint_icon(
                        ui.painter(),
                        Rect::from_center_size(r.center(), vec2(18.0, 18.0)),
                        Icon::Library,
                        pal.text_muted,
                        1.8,
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("No libraries installed")
                            .font(semibold(13.0))
                            .color(pal.text),
                    );
                    ui.label(
                        RichText::new(
                            "Type a library name above to search the Arduino Library Manager.",
                        )
                        .font(font(12.0))
                        .color(pal.text_muted),
                    );
                });
                return;
            }
            let mut selected_versions = self.libraries.selected_versions.clone();
            let busy = &self.busy;
            let mut pending: Option<LibAction> = None;
            ScrollArea::vertical()
                .id_salt("libraries-installed-scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    for lib in &installed {
                        draw_library_card(
                            ui,
                            &pal,
                            lib,
                            false,
                            &mut selected_versions,
                            busy,
                            &mut pending,
                        );
                    }
                    ui.add_space(10.0);
                });
            self.libraries.selected_versions = selected_versions;
            self.apply_lib_action(pending, &ctx);
            return;
        }

        // ---------- Search results view ------------------------------------
        if self.libraries.loading_search && self.libraries.results.is_empty() {
            ui.add_space(24.0);
            ui.vertical_centered(|ui| {
                ui.spinner();
                ui.add_space(6.0);
                ui.label(
                    RichText::new(format!("Searching for \"{query}\"..."))
                        .font(font(13.0))
                        .color(pal.text_muted),
                );
            });
            return;
        }
        if self.libraries.last_search_query != query && self.libraries.loading_search {
            ui.add_space(24.0);
            ui.vertical_centered(|ui| {
                ui.spinner();
                ui.add_space(6.0);
                ui.label(
                    RichText::new(format!("Searching for \"{query}\"..."))
                        .font(font(13.0))
                        .color(pal.text_muted),
                );
            });
            return;
        }
        let mut results: Vec<Library> = self
            .libraries
            .results
            .iter()
            .filter(|l| !self.libraries.only_installed || l.installed_version.is_some())
            .cloned()
            .collect();
        if results.is_empty() {
            if !self.libraries.loading_search && self.libraries.last_search_query == query {
                ui.add_space(24.0);
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new("No libraries found")
                            .font(semibold(13.0))
                            .color(pal.text),
                    );
                    ui.label(
                        RichText::new("Check the spelling or try another search term.")
                            .font(font(12.0))
                            .color(pal.text_muted),
                    );
                });
            }
            return;
        }
        // Sort: installed first, then relevance order (name match first), then name.
        let ql = query.to_lowercase();
        results.sort_by(|a, b| {
            let ai = a.installed_version.is_some();
            let bi = b.installed_version.is_some();
            bi.cmp(&ai)
                .then_with(|| {
                    let a_exact = a.name.to_lowercase() == ql;
                    let b_exact = b.name.to_lowercase() == ql;
                    b_exact.cmp(&a_exact)
                })
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        let mut selected_versions = self.libraries.selected_versions.clone();
        let busy = &self.busy;
        let mut pending: Option<LibAction> = None;
        ScrollArea::vertical()
            .id_salt("libraries-results-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                for lib in &results {
                    draw_library_card(
                        ui,
                        &pal,
                        lib,
                        true,
                        &mut selected_versions,
                        busy,
                        &mut pending,
                    );
                }
                ui.add_space(10.0);
            });
        self.libraries.selected_versions = selected_versions;
        self.apply_lib_action(pending, &ctx);
    }

    fn apply_lib_action(&mut self, action: Option<LibAction>, ctx: &egui::Context) {
        match action {
            Some(LibAction::Install { name, version }) => self.install_library(name, version, ctx),
            Some(LibAction::Remove { name }) => self.remove_library(name, ctx),
            None => {}
        }
    }

    // ==================================================================
    // Debug
    // ==================================================================

    fn render_debug_panel(&mut self, ui: &mut Ui, pal: &Palette) {
        let ctx = ui.ctx().clone();
        let pal = pal.clone();
        self.panel_header(ui, &pal, "DEBUG", |_ui, _app| {});
        ScrollArea::vertical()
            .id_salt("debug-panel-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                Frame::NONE
                    .inner_margin(Margin::symmetric(14, 8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let (r, _) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::hover());
                        ui.painter().circle_filled(r.center(), 20.0, pal.info_bg);
                        paint_icon(ui.painter(), Rect::from_center_size(r.center(), vec2(22.0, 22.0)), Icon::Bug, pal.accent, 1.8);
                        ui.add_space(8.0);
                        ui.label(RichText::new("Hardware Debugger").font(semibold(14.5)).color(pal.text));
                        ui.add_space(2.0);
                        ui.label(
                            RichText::new(
                                "On-chip debugging is not available in this build of Arduino Ride. Use Verify and Upload, or open the Serial Monitor/Plotter to inspect your sketch at runtime.",
                            )
                            .font(font(12.5))
                            .color(pal.text_muted),
                        );
                        ui.add_space(12.0);
                        if icon_text_button(ui, &pal, Icon::Check, "Verify / Compile", ButtonKind::Secondary, self.sketch.is_some() && self.cli.is_some(), 0.0).clicked() {
                            self.start_verify(false, false, &ctx);
                        }
                        ui.add_space(6.0);
                        if icon_text_button(ui, &pal, Icon::Upload, "Upload", ButtonKind::Secondary, self.sketch.is_some() && self.cli.is_some(), 0.0).clicked() {
                            self.start_upload(false, &ctx);
                        }
                        ui.add_space(16.0);
                        ui.separator();
                        ui.add_space(10.0);
                        ui.label(RichText::new("LAST BUILD").font(semibold(11.0)).color(pal.text_muted));
                        ui.add_space(4.0);
                        match &self.output.last_build {
                            Some(b) => {
                                ui.label(RichText::new(format!("Board: {}", b.fqbn)).font(font(12.5)).color(pal.text));
                                ui.label(RichText::new("Options:").font(font(12.5)).color(pal.text_muted));
                                if b.options.is_empty() {
                                    ui.label(RichText::new("  (defaults)").font(mono(12.0)).color(pal.text_muted));
                                } else {
                                    for (k, v) in &b.options {
                                        ui.label(RichText::new(format!("  {k} = {v}")).font(mono(12.0)).color(pal.text));
                                    }
                                }
                                ui.add_space(4.0);
                                if !self.output.memory.is_empty() {
                                    for m in &self.output.memory {
                                        ui.label(
                                            RichText::new(format!(
                                                "{}: {} / {} bytes ({:.1}%)",
                                                m.name, m.size, m.max_size, m.percent()
                                            ))
                                            .font(mono(12.0))
                                            .color(pal.text),
                                        );
                                    }
                                    ui.add_space(4.0);
                                }
                                ui.label(
                                    RichText::new(b.build_path.to_string_lossy())
                                        .font(font(11.5))
                                        .color(pal.text_muted),
                                );
                            }
                            None => {
                                ui.label(
                                    RichText::new("Nothing compiled yet. Verify a sketch to populate build information.")
                                        .font(font(12.5))
                                        .color(pal.text_muted),
                                );
                            }
                        }
                        ui.add_space(16.0);
                        ui.separator();
                        ui.add_space(10.0);
                        ui.label(RichText::new("SERIAL").font(semibold(11.0)).color(pal.text_muted));
                        ui.add_space(4.0);
                        if icon_text_button(ui, &pal, Icon::Monitor, "Serial Monitor", ButtonKind::Ghost, true, 0.0).clicked() {
                            self.toggle_serial_monitor(&ctx);
                        }
                        if icon_text_button(ui, &pal, Icon::Plotter, "Serial Plotter", ButtonKind::Ghost, true, 0.0).clicked() {
                            self.toggle_serial_plotter(&ctx);
                        }
                    });
            });
    }

    // ==================================================================
    // Search
    // ==================================================================

    fn render_search_panel(&mut self, ui: &mut Ui, pal: &Palette) {
        let pal = pal.clone();
        self.panel_header(ui, &pal, "SEARCH", |_ui, _app| {});
        let mut changed = false;
        Frame::NONE
            .inner_margin(Margin {
                left: 12,
                right: 12,
                top: 0,
                bottom: 6,
            })
            .show(ui, |ui| {
                let width = ui.available_width();
                let resp = text_field(
                    ui,
                    &pal,
                    "workspace-search",
                    &mut self.search.query,
                    "Search in sketch...",
                    width,
                    InputKind::Search,
                );
                changed = resp.changed();
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if chip(ui, &pal, "Aa", self.search.case_sensitive).clicked() {
                        self.search.case_sensitive = !self.search.case_sensitive;
                        changed = true;
                    }
                    let count = self.search.results.len();
                    let mut summary = if self.search.searched_query.trim().is_empty() {
                        String::new()
                    } else {
                        format!(
                            "{count}{} result{}",
                            if self.search.truncated { "+" } else { "" },
                            if count == 1 { "" } else { "s" }
                        )
                    };
                    if self.search.truncated {
                        summary = format!("{count}+ results (first {count} shown)");
                    }
                    ui.label(
                        RichText::new(summary)
                            .font(font(11.5))
                            .color(pal.text_muted),
                    );
                });
            });
        if changed {
            self.run_workspace_search();
        }
        if self.search.query.trim().is_empty() {
            ui.add_space(22.0);
            ui.vertical_centered(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::hover());
                ui.painter().circle_filled(r.center(), 17.0, pal.hover_bg);
                paint_icon(
                    ui.painter(),
                    Rect::from_center_size(r.center(), vec2(19.0, 19.0)),
                    Icon::Search,
                    pal.text_muted,
                    1.8,
                );
                ui.add_space(6.0);
                ui.label(
                    RichText::new("Search the current sketch")
                        .font(semibold(13.0))
                        .color(pal.text),
                );
                ui.label(
                    RichText::new("Find text across every file in the open sketch.")
                        .font(font(12.0))
                        .color(pal.text_muted),
                );
            });
            return;
        }
        if self.search.results.is_empty() {
            ui.add_space(22.0);
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new("No results found")
                        .font(semibold(13.0))
                        .color(pal.text),
                );
            });
            return;
        }
        let sketch_dir = self.sketch.as_ref().map(|s| s.dir.clone());
        let mut clicked: Option<SearchHit> = None;
        let results = self.search.results.clone();
        ScrollArea::vertical()
            .id_salt("workspace-search-results")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let mut last_file: Option<PathBuf> = None;
                for hit in &results {
                    if last_file.as_ref() != Some(&hit.path) {
                        let rel = sketch_dir
                            .as_ref()
                            .and_then(|d| hit.path.strip_prefix(d).ok())
                            .map(|p| p.to_string_lossy().replace('\\', "/"))
                            .unwrap_or_else(|| hit.path.to_string_lossy().into_owned());
                        Frame::NONE
                            .inner_margin(Margin {
                                left: 14,
                                right: 12,
                                top: 8,
                                bottom: 3,
                            })
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    let (r, _) =
                                        ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                                    paint_icon(ui.painter(), r, Icon::File, pal.accent, 1.7);
                                    ui.label(
                                        RichText::new(rel).font(semibold(12.5)).color(pal.accent),
                                    );
                                });
                            });
                        last_file = Some(hit.path.clone());
                    }
                    let (rect, resp) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
                    let painter = ui.painter_at(rect);
                    if resp.hovered() {
                        painter.rect_filled(
                            rect.shrink2(vec2(6.0, 1.0)),
                            CornerRadius::same(4),
                            pal.hover_bg,
                        );
                    }
                    painter.text(
                        pos2(rect.left() + 24.0, rect.top() + 4.0),
                        Align2::LEFT_TOP,
                        format!("Ln {}, Col {}", hit.line, hit.column),
                        semibold(11.5),
                        pal.text_muted,
                    );
                    let preview = truncate_chars(&hit.preview, 64);
                    painter.text(
                        pos2(rect.left() + 24.0, rect.top() + 19.0),
                        Align2::LEFT_TOP,
                        preview,
                        mono(11.5),
                        pal.text,
                    );
                    if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        clicked = Some(hit.clone());
                    }
                }
                ui.add_space(10.0);
            });
        if let Some(hit) = clicked {
            self.reveal_search_hit(&hit);
        }
    }

    // ==================================================================
    // Shared error helpers
    // ==================================================================

    fn render_cli_missing(&mut self, ui: &mut Ui, pal: &Palette) {
        let msg = self.cli_missing_message();
        Frame::NONE
            .inner_margin(Margin::symmetric(14, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                Frame::NONE
                    .fill(pal.warning_bg)
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new("Arduino CLI is required")
                                .font(semibold(13.0))
                                .color(pal.text),
                        );
                        ui.add_space(2.0);
                        ui.label(RichText::new(msg).font(font(12.0)).color(pal.text_muted));
                    });
                ui.add_space(8.0);
                if icon_text_button(
                    ui,
                    pal,
                    Icon::Settings,
                    "Open Preferences",
                    ButtonKind::Secondary,
                    true,
                    0.0,
                )
                .clicked()
                {
                    self.open_preferences_dialog();
                }
                ui.add_space(6.0);
                if icon_text_button(
                    ui,
                    pal,
                    Icon::External,
                    "Installation Guide",
                    ButtonKind::Ghost,
                    true,
                    0.0,
                )
                .clicked()
                {
                    let _ =
                        open::that("https://arduino.github.io/arduino-cli/latest/installation/");
                }
            });
    }

    fn error_banner(&self, ui: &mut Ui, pal: &Palette, message: &str) {
        Frame::NONE
            .fill(pal.error_bg)
            .corner_radius(CornerRadius::same(6))
            .inner_margin(Margin::same(8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(message).font(font(12.0)).color(pal.error));
            });
    }
}

// ======================================================================
// Tree painting
// ======================================================================

#[allow(clippy::too_many_arguments)]
fn paint_tree(
    ui: &mut Ui,
    node: &SketchTreeNode,
    depth: usize,
    expanded: &HashSet<PathBuf>,
    selected_dir: Option<&Path>,
    pal: &Palette,
    actions: &mut Vec<TreeAction>,
) {
    for child in &node.children {
        let indent = 10.0 + depth as f32 * 14.0;
        let width = ui.available_width();
        let (rect, resp) = ui.allocate_exact_size(vec2(width, 27.0), Sense::click());
        let painter = ui.painter_at(rect);
        let selected = child.is_sketch
            && selected_dir
                .map(|d| super::controller::paths_same(d, &child.path))
                .unwrap_or(false);
        let row = rect.shrink2(vec2(4.0, 1.0));
        if selected {
            painter.rect_filled(row, CornerRadius::same(5), pal.selected_bg);
            painter.rect_filled(
                Rect::from_min_max(
                    pos2(row.left(), row.top() + 5.0),
                    pos2(row.left() + 2.5, row.bottom() - 5.0),
                ),
                CornerRadius::same(2),
                pal.accent,
            );
        } else if resp.hovered() {
            painter.rect_filled(row, CornerRadius::same(5), pal.hover_bg);
        }
        let cy = rect.center().y;
        let mut text_x = rect.left() + indent;
        if child.is_sketch {
            let icon_rect = Rect::from_min_size(pos2(text_x, cy - 8.0), vec2(16.0, 16.0));
            paint_icon(
                &painter,
                icon_rect,
                Icon::Sketch,
                if selected { pal.accent } else { pal.text_muted },
                1.7,
            );
            text_x += 22.0;
        } else {
            let is_open = expanded.contains(&child.path);
            let chev_rect = Rect::from_min_size(pos2(text_x - 2.0, cy - 8.0), vec2(16.0, 16.0));
            paint_icon(
                &painter,
                chev_rect,
                if is_open {
                    Icon::ChevronDown
                } else {
                    Icon::ChevronRight
                },
                pal.text_muted,
                1.8,
            );
            text_x += 16.0;
            let icon_rect = Rect::from_min_size(pos2(text_x, cy - 8.0), vec2(16.0, 16.0));
            paint_icon(
                &painter,
                icon_rect,
                if is_open {
                    Icon::FolderOpen
                } else {
                    Icon::Folder
                },
                pal.text_muted,
                1.7,
            );
            text_x += 22.0;
        }
        let name_color = if selected {
            pal.text
        } else if child.is_sketch {
            pal.text
        } else {
            pal.text_muted
        };
        painter.with_clip_rect(rect.intersect(ui.clip_rect())).text(
            pos2(text_x, cy),
            Align2::LEFT_CENTER,
            truncate_chars(&child.name, 34),
            if selected || child.is_sketch {
                semibold(13.0)
            } else {
                font(13.0)
            },
            name_color,
        );

        if child.is_sketch {
            let mut menu_action: Option<TreeAction> = None;
            let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
            let _ = resp.context_menu(|ui| {
                ui.set_min_width(170.0);
                if ui.button("Open").clicked() {
                    menu_action = Some(TreeAction::Open(child.path.clone()));
                    ui.close();
                }
                if ui.button("Show in Folder").clicked() {
                    let _ = open::that(&child.path);
                    ui.close();
                }
                ui.separator();
                if ui
                    .button(RichText::new("Delete Sketch...").color(pal.error))
                    .clicked()
                {
                    menu_action = Some(TreeAction::DeleteSketch(child.path.clone()));
                    ui.close();
                }
            });
            if let Some(a) = menu_action {
                actions.push(a);
            } else if resp.clicked() {
                actions.push(TreeAction::Open(child.path.clone()));
            }
        } else {
            let is_open = expanded.contains(&child.path);
            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                actions.push(TreeAction::Toggle(child.path.clone()));
            }
            if is_open {
                paint_tree(ui, child, depth + 1, expanded, selected_dir, pal, actions);
            }
        }
    }
}

// ======================================================================
// Boards Manager cards
// ======================================================================

fn draw_core_card(
    ui: &mut Ui,
    pal: &Palette,
    core: &CorePlatform,
    selected_versions: &mut HashMap<String, String>,
    busy: &BusyMap,
    pending: &mut Option<CoreAction>,
) {
    let key = busy_key_core(&core.id);
    let busy_now = busy.contains_key(&key);
    let installed = core.installed_version.clone();
    let latest = core.latest_version.clone();

    // Determine the selected version for the dropdown.
    let mut versions: Vec<String> = core.available_versions.clone();
    if versions.is_empty() {
        if let Some(l) = &latest {
            versions.push(l.clone());
        }
        if let Some(i) = &installed {
            if !versions.contains(i) {
                versions.push(i.clone());
            }
        }
    }
    let default_version = latest
        .clone()
        .or_else(|| installed.clone())
        .or_else(|| versions.last().cloned())
        .unwrap_or_default();
    let mut selected = selected_versions
        .get(&core.id)
        .cloned()
        .filter(|v| versions.contains(v))
        .unwrap_or(default_version);
    if selected_versions
        .get(&core.id)
        .map(|v| v != &selected)
        .unwrap_or(true)
    {
        selected_versions.insert(core.id.clone(), selected.clone());
    }

    Frame::NONE
        .inner_margin(Margin {
            left: 14,
            right: 14,
            top: 10,
            bottom: 12,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            // Title + author
            ui.label(
                RichText::new(&core.name)
                    .font(semibold(14.5))
                    .color(pal.text),
            );
            if !core.maintainer.is_empty() {
                ui.label(
                    RichText::new(format!("by {}", core.maintainer))
                        .font(font(12.5))
                        .color(pal.text_muted),
                );
            }
            ui.add_space(5.0);
            // Badges
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 5.0);
                if let Some(inst) = &installed {
                    pill(
                        ui,
                        pal,
                        &format!("{inst} installed"),
                        pal.info_bg,
                        pal.accent,
                        11.5,
                    );
                }
                if core.has_update() {
                    if let Some(l) = &latest {
                        pill(
                            ui,
                            pal,
                            &format!("Update available: {l}"),
                            pal.warning_bg,
                            pal.warning,
                            11.5,
                        );
                    }
                }
                if installed.is_some() && !core.has_update() {
                    if let Some(l) = &latest {
                        if installed.as_deref() != Some(l.as_str()) {
                            pill(
                                ui,
                                pal,
                                &format!("Latest: {l}"),
                                pal.hover_bg,
                                pal.text_muted,
                                11.5,
                            );
                        }
                    }
                }
            });
            ui.add_space(5.0);
            // Description / boards list
            if !core.boards.is_empty() {
                let full = core.boards.join(", ");
                let short = truncate_chars(&full, 170);
                ui.label(
                    RichText::new(format!("Boards included in this package: {short}"))
                        .font(font(12.5))
                        .color(pal.text),
                )
                .on_hover_text(full);
            } else if !core.types.is_empty() {
                ui.label(
                    RichText::new(format!("Type: {}", core.types.join(", ")))
                        .font(font(12.5))
                        .color(pal.text),
                );
            }
            if !core.website.is_empty() {
                ui.add_space(2.0);
                ui.add(egui::Hyperlink::from_label_and_url(
                    RichText::new("More info")
                        .font(font(12.5))
                        .color(pal.accent),
                    &core.website,
                ));
            }
            if !core.id.is_empty() {
                ui.label(
                    RichText::new(&core.id)
                        .font(mono(11.0))
                        .color(pal.text_faint),
                );
            }
            ui.add_space(7.0);
            if busy_now {
                ui.horizontal(|ui| {
                    ui.spinner();
                    let action_word = if installed.is_some()
                        && selected != installed.clone().unwrap_or_default()
                    {
                        if compare_versions(&selected, installed.as_deref().unwrap_or("0"))
                            == Ordering::Greater
                        {
                            "Updating..."
                        } else {
                            "Installing..."
                        }
                    } else if installed.is_some() {
                        "Removing..."
                    } else {
                        "Installing..."
                    };
                    ui.label(
                        RichText::new(action_word)
                            .font(semibold(12.5))
                            .color(pal.text_muted),
                    );
                });
            } else {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let mut new_selected = selected.clone();
                    egui::ComboBox::from_id_salt(("core-version", &core.id))
                        .width(126.0)
                        .selected_text(
                            RichText::new(if selected.is_empty() {
                                "—"
                            } else {
                                &selected
                            })
                            .font(semibold(12.5)),
                        )
                        .show_ui(ui, |ui| {
                            ui.set_min_width(126.0);
                            for ver in versions.iter().rev() {
                                let mut text = ver.clone();
                                if installed.as_deref() == Some(ver.as_str()) {
                                    text.push_str("  (installed)");
                                }
                                if ui.selectable_label(&new_selected == ver, text).clicked() {
                                    new_selected = ver.clone();
                                }
                            }
                        });
                    if new_selected != selected {
                        selected = new_selected;
                        selected_versions.insert(core.id.clone(), selected.clone());
                    }
                    let is_installed_selected = installed.as_deref() == Some(selected.as_str());
                    if is_installed_selected {
                        if icon_text_button(
                            ui,
                            pal,
                            Icon::Trash,
                            "REMOVE",
                            ButtonKind::Outline,
                            true,
                            0.0,
                        )
                        .clicked()
                        {
                            *pending = Some(CoreAction::Remove {
                                id: core.id.clone(),
                                name: core.name.clone(),
                            });
                        }
                    } else {
                        let label = if installed.is_some() {
                            if latest.as_deref() == Some(selected.as_str()) {
                                "UPDATE"
                            } else {
                                "INSTALL"
                            }
                        } else {
                            "INSTALL"
                        };
                        if icon_text_button(
                            ui,
                            pal,
                            Icon::Install,
                            label,
                            ButtonKind::Secondary,
                            true,
                            0.0,
                        )
                        .clicked()
                        {
                            let spec = if selected.is_empty() {
                                core.id.clone()
                            } else {
                                format!("{}@{}", core.id, selected)
                            };
                            *pending = Some(CoreAction::Install {
                                spec,
                                base_id: core.id.clone(),
                                name: core.name.clone(),
                            });
                        }
                    }
                });
            }
        });
    // Separator between cards.
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter_at(rect).hline(
        rect.x_range(),
        rect.center().y,
        Stroke::new(1.0, pal.border),
    );
}

// ======================================================================
// Library Manager cards
// ======================================================================

fn draw_library_card(
    ui: &mut Ui,
    pal: &Palette,
    lib: &Library,
    is_search: bool,
    selected_versions: &mut HashMap<String, String>,
    busy: &BusyMap,
    pending: &mut Option<LibAction>,
) {
    let key = busy_key_lib(&lib.name);
    let busy_now = busy.contains_key(&key);
    let installed = lib.installed_version.clone();
    let latest = lib.latest_version.clone();

    let mut versions: Vec<String> = lib.available_versions.clone();
    if lib.available_versions.is_empty() && lib.version.is_empty() == false {
        versions.push(lib.version.clone());
    } else if let Some(v) = lib.available_versions.first() {
        let _ = v;
    }
    if let Some(l) = &latest {
        if !l.is_empty() && !versions.contains(l) {
            versions.push(l.clone());
        }
    }
    if let Some(i) = &installed {
        if !versions.contains(i) {
            versions.push(i.clone());
        }
    }
    versions.sort_by(|a, b| compare_versions(a, b));
    versions.dedup();
    let default_version = latest
        .clone()
        .filter(|v| !v.is_empty())
        .or_else(|| installed.clone())
        .or_else(|| versions.last().cloned())
        .unwrap_or_default();
    let mut selected = selected_versions
        .get(&lib.name)
        .cloned()
        .filter(|v| versions.contains(v))
        .unwrap_or(default_version);
    if selected_versions
        .get(&lib.name)
        .map(|v| v != &selected)
        .unwrap_or(true)
    {
        selected_versions.insert(lib.name.clone(), selected.clone());
    }

    Frame::NONE
        .inner_margin(Margin {
            left: 14,
            right: 14,
            top: 10,
            bottom: 12,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            // Title: Name + "by author" on same/next line.
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                ui.label(
                    RichText::new(&lib.name)
                        .font(semibold(14.5))
                        .color(pal.text),
                );
                if !lib.author.is_empty() {
                    ui.label(
                        RichText::new(format!("by {}", truncate_chars(&lib.author, 42)))
                            .font(font(12.5))
                            .color(pal.text_muted),
                    );
                }
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 5.0);
                if let Some(inst) = &installed {
                    pill(
                        ui,
                        pal,
                        &format!("{inst} installed"),
                        pal.info_bg,
                        pal.accent,
                        11.5,
                    );
                }
                if lib.has_update() {
                    if let Some(l) = &latest {
                        pill(
                            ui,
                            pal,
                            &format!("{l} available"),
                            pal.warning_bg,
                            pal.warning,
                            11.5,
                        );
                    }
                }
            });
            ui.add_space(5.0);
            if !lib.sentence.is_empty() {
                let sentence = truncate_chars(&lib.sentence, 230);
                let resp = ui.label(RichText::new(sentence).font(font(12.5)).color(pal.text));
                if !lib.paragraph.is_empty() {
                    let hover = truncate_chars(&lib.paragraph.replace('\n', " "), 500);
                    resp.on_hover_text(hover);
                }
            }
            if !lib.category.is_empty() || !lib.architectures.is_empty() {
                let mut meta = Vec::new();
                if !lib.category.is_empty() {
                    meta.push(format!("Category: {}", lib.category));
                }
                if !lib.architectures.is_empty() {
                    meta.push(format!("Architectures: {}", lib.architectures.join(", ")));
                }
                ui.label(
                    RichText::new(truncate_chars(&meta.join("  ·  "), 110))
                        .font(font(11.0))
                        .color(pal.text_muted),
                );
            }
            if !lib.website.is_empty() {
                ui.add_space(1.0);
                ui.add(egui::Hyperlink::from_label_and_url(
                    RichText::new("More info")
                        .font(font(12.5))
                        .color(pal.accent),
                    &lib.website,
                ));
            }
            ui.add_space(7.0);
            if busy_now {
                ui.horizontal(|ui| {
                    ui.spinner();
                    let word = if installed.is_some()
                        && selected == installed.clone().unwrap_or_default()
                    {
                        "Removing..."
                    } else {
                        "Installing..."
                    };
                    ui.label(
                        RichText::new(word)
                            .font(semibold(12.5))
                            .color(pal.text_muted),
                    );
                });
            } else {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    // Version selector
                    let mut new_selected = selected.clone();
                    let combo_width = if installed.is_some() { 116.0 } else { 136.0 };
                    egui::ComboBox::from_id_salt(("lib-version", &lib.name, is_search))
                        .width(combo_width)
                        .selected_text(
                            RichText::new(if selected.is_empty() {
                                "—"
                            } else {
                                &selected
                            })
                            .font(semibold(12.5)),
                        )
                        .show_ui(ui, |ui| {
                            ui.set_min_width(150.0);
                            for ver in versions.iter().rev() {
                                let mut text = ver.clone();
                                if installed.as_deref() == Some(ver.as_str()) {
                                    text.push_str("  (installed)");
                                }
                                if ui.selectable_label(&new_selected == ver, text).clicked() {
                                    new_selected = ver.clone();
                                }
                            }
                        });
                    if new_selected != selected {
                        selected = new_selected;
                        selected_versions.insert(lib.name.clone(), selected.clone());
                    }
                    let selected_is_installed = installed.as_deref() == Some(selected.as_str());
                    if !selected_is_installed {
                        let installed_has_update = lib.has_update();
                        let label = if installed.is_some() {
                            if installed_has_update && latest.as_deref() == Some(selected.as_str())
                            {
                                "UPDATE"
                            } else {
                                "INSTALL"
                            }
                        } else {
                            "INSTALL"
                        };
                        if icon_text_button(
                            ui,
                            pal,
                            Icon::Install,
                            label,
                            ButtonKind::Secondary,
                            true,
                            0.0,
                        )
                        .clicked()
                        {
                            let version = if selected.is_empty()
                                || latest.as_deref() == Some(selected.as_str())
                            {
                                None
                            } else {
                                Some(selected.clone())
                            };
                            *pending = Some(LibAction::Install {
                                name: lib.name.clone(),
                                version,
                            });
                        }
                    }
                    if let Some(_inst) = &installed {
                        if icon_button(ui, pal, Icon::Trash, "Remove library", true, 28.0).clicked()
                        {
                            *pending = Some(LibAction::Remove {
                                name: lib.name.clone(),
                            });
                        }
                    }
                });
            }
        });
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter_at(rect).hline(
        rect.x_range(),
        rect.center().y,
        Stroke::new(1.0, pal.border),
    );
}

pub fn truncate_chars(text: &str, max: usize) -> String {
    let single_line = text.replace(['\n', '\r'], " ");
    if single_line.chars().count() <= max {
        single_line
    } else {
        let mut s: String = single_line.chars().take(max.saturating_sub(1)).collect();
        s.push('…');
        s
    }
}
