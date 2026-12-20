//! Main menu bar: File, Edit, Sketch, Tools and Help.

use super::state::{PendingAction, SidebarView};
use super::DuinoRideApp;
use crate::model::Library;
use crate::sketches::{ExampleGroup, SketchTreeNode};
use eframe::egui::{self, Button, Context, RichText, Ui};

const DUINO_REPO: &str = "https://github.com/Therecalloftheonion/Duino-Ride";
const MCP_GUIDE: &str = "https://github.com/Therecalloftheonion/Duino-Ride/blob/main/docs/mcp.md";
const DOCS: &str = "https://docs.arduino.cc";
const GETTING_STARTED: &str =
    "https://docs.arduino.cc/software/ide-v2/tutorials/getting-started-ide-v2/";
const ENVIRONMENT: &str =
    "https://docs.arduino.cc/software/ide-v2/tutorials/getting-started-ide-v2/#environment";
const TROUBLESHOOTING: &str =
    "https://support.arduino.cc/hc/en-us/categories/360002212660-Software-and-Downloads";
const REFERENCE: &str = "https://www.arduino.cc/reference/en/";
const FAQ: &str = "https://support.arduino.cc/hc/en-us";
const ARDUINO_CC: &str = "https://www.arduino.cc/";
const PRIVACY: &str = "https://www.arduino.cc/en/privacy-policy";

fn item(ui: &mut Ui, label: &str, shortcut: &str, enabled: bool) -> bool {
    let mut button = Button::new(RichText::new(label).font(super::theme::font(13.5)));
    if !shortcut.is_empty() {
        button = button.shortcut_text(RichText::new(shortcut).font(super::theme::font(12.0)));
    }
    ui.add_enabled(enabled, button).clicked()
}

fn submenu_label(text: &str) -> RichText {
    RichText::new(text).font(super::theme::font(13.5))
}

fn collect_sketches(node: &SketchTreeNode, out: &mut Vec<(String, std::path::PathBuf)>) {
    for child in &node.children {
        if child.is_sketch {
            out.push((child.name.clone(), child.path.clone()));
        } else {
            collect_sketches(child, out);
        }
    }
}

fn menu_example_group(ui: &mut Ui, app: &mut DuinoRideApp, group: &ExampleGroup, ctx: &Context) {
    for child in &group.children {
        let label = child.name.clone();
        let child_clone = child.clone();
        let ctx2 = ctx.clone();
        ui.menu_button(submenu_label(&label), |ui| {
            menu_example_group(ui, app, &child_clone, &ctx2);
        });
    }
    for ex in &group.examples {
        let label = ex.name.clone();
        let dir = ex.dir.clone();
        let ctx2 = ctx.clone();
        if ui.button(submenu_label(&label)).clicked() {
            ui.close();
            app.request_action(PendingAction::OpenExample(dir), &ctx2);
        }
    }
}

impl DuinoRideApp {
    pub fn render_menu_bar(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let has_sketch = self.sketch.is_some();
        let has_cli = self.cli.is_some();
        let busy = self.compiling || self.uploading;
        let can_build = has_sketch && has_cli && !busy;
        let has_editor = self.active_tab.is_some();

        egui::MenuBar::new().ui(ui, |ui| {
            // ---------------- File -------------------------------------
            ui.menu_button("File", |ui| {
                ui.set_min_width(250.0);
                if item(ui, "New Sketch", "Ctrl+N", true) {
                    ui.close();
                    self.request_action(PendingAction::NewSketch, &ctx);
                }
                if item(ui, "Open...", "Ctrl+O", true) {
                    ui.close();
                    self.open_sketch_dialog(&ctx);
                }
                // Open Recent
                let recents = self.settings.recent_sketches.clone();
                ui.menu_button(submenu_label("Open Recent"), |ui| {
                    ui.set_min_width(280.0);
                    if recents.is_empty() {
                        ui.add_enabled(false, Button::new("No recent sketches"));
                    }
                    for recent in &recents {
                        let path = std::path::PathBuf::from(recent);
                        let name = path
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_else(|| recent.clone());
                        let exists = path.is_dir();
                        if ui
                            .add_enabled(exists, Button::new(submenu_label(&name)))
                            .on_hover_text(recent)
                            .clicked()
                        {
                            ui.close();
                            self.request_action(PendingAction::OpenSketch(path.clone()), &ctx);
                        }
                    }
                });
                // Sketchbook
                let mut sketches_list = Vec::new();
                collect_sketches(&self.tree, &mut sketches_list);
                sketches_list.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
                ui.menu_button(submenu_label("Sketchbook"), |ui| {
                    ui.set_min_width(220.0);
                    if sketches_list.is_empty() {
                        ui.add_enabled(false, Button::new("No sketches in the sketchbook"));
                    }
                    for (name, path) in sketches_list.iter().take(40) {
                        if ui.button(submenu_label(name)).clicked() {
                            ui.close();
                            self.request_action(PendingAction::OpenSketch(path.clone()), &ctx);
                        }
                    }
                    ui.separator();
                    if item(ui, "Show Sketchbook Folder", "", true) {
                        ui.close();
                        let _ = open::that(self.settings.sketchbook_path());
                    }
                });
                // Examples
                let builtin = self.examples.builtin.clone();
                let platform_libs = self.examples.platform_libraries.clone();
                let user_libs = self.examples.user_libraries.clone();
                let examples_loaded = self.examples_loaded;
                ui.menu_button(submenu_label("Examples"), |ui| {
                    ui.set_min_width(230.0);
                    if !examples_loaded {
                        ui.add_enabled(false, Button::new("Loading examples..."));
                    }
                    if let Some(builtin) = &builtin {
                        let group = builtin.clone();
                        ui.menu_button(submenu_label("Built-in examples"), |ui| {
                            menu_example_group(ui, self, &group, &ctx);
                        });
                    }
                    if !platform_libs.is_empty() {
                        ui.menu_button(submenu_label("Examples from installed libraries"), |ui| {
                            for lib in &platform_libs {
                                let group = lib.clone();
                                ui.menu_button(submenu_label(&group.name), |ui| {
                                    menu_example_group(ui, self, &group, &ctx);
                                });
                            }
                        });
                    }
                    if !user_libs.is_empty() {
                        ui.menu_button(submenu_label("Examples from Custom Libraries"), |ui| {
                            for lib in &user_libs {
                                let group = lib.clone();
                                ui.menu_button(submenu_label(&group.name), |ui| {
                                    menu_example_group(ui, self, &group, &ctx);
                                });
                            }
                        });
                    }
                    if builtin.is_none() && platform_libs.is_empty() && user_libs.is_empty() {
                        ui.add_enabled(false, Button::new("No examples found"));
                    }
                    ui.separator();
                    if item(ui, "Refresh Examples", "", true) {
                        ui.close();
                        self.refresh_examples(&ctx);
                    }
                });
                ui.separator();
                if item(
                    ui,
                    "Import Settings and Libraries from Arduino IDE...",
                    "",
                    true,
                ) {
                    ui.close();
                    self.open_setup_dialog();
                }
                ui.separator();
                if item(ui, "Save", "Ctrl+S", has_sketch) {
                    ui.close();
                    let _ = self.save_active(&ctx);
                }
                if item(ui, "Save As...", "Ctrl+Shift+S", has_sketch) {
                    ui.close();
                    let _ = self.save_as(&ctx);
                }
                if item(ui, "Close", "Ctrl+W", has_sketch) {
                    ui.close();
                    self.request_action(PendingAction::CloseSketch, &ctx);
                }
                ui.separator();
                if item(ui, "Preferences...", "Ctrl+,", true) {
                    ui.close();
                    self.open_preferences_dialog();
                }
                ui.menu_button(submenu_label("Advanced"), |ui| {
                    let ok = has_cli;
                    if item(ui, "Update Indexes", "", ok) {
                        ui.close();
                        self.update_indexes(&ctx);
                    }
                    if item(ui, "Update Core Index", "", ok) {
                        ui.close();
                        self.update_core_index(&ctx);
                    }
                    if item(ui, "Update Library Index", "", ok) {
                        ui.close();
                        self.update_library_index(&ctx);
                    }
                });
                ui.separator();
                if item(ui, "Quit", "Ctrl+Q", true) {
                    ui.close();
                    self.request_action(PendingAction::Quit, &ctx);
                }
            });

            // ---------------- Edit -------------------------------------
            ui.menu_button("Edit", |ui| {
                ui.set_min_width(250.0);
                if item(ui, "Undo", "Ctrl+Z", has_editor) {
                    self.undo_active(&ctx);
                }
                if item(ui, "Redo", "Ctrl+Y", has_editor) {
                    self.redo_active(&ctx);
                }
                ui.separator();
                if item(ui, "Cut", "Ctrl+X", has_editor) {
                    self.cut_active(&ctx);
                }
                if item(ui, "Copy", "Ctrl+C", has_editor) {
                    self.copy_active(&ctx);
                }
                if item(ui, "Paste", "Ctrl+V", has_editor) {
                    self.paste_active(&ctx);
                }
                if item(ui, "Copy for Forum", "Ctrl+Shift+C", has_editor) {
                    self.copy_forum_active(&ctx);
                }
                if item(ui, "Select All", "Ctrl+A", has_editor) {
                    self.select_all_active(&ctx);
                }
                ui.separator();
                if item(ui, "Comment/Uncomment", "Ctrl+/", has_editor) {
                    self.toggle_comment_active(&ctx);
                }
                if item(ui, "Increase Indent", "", has_editor) {
                    self.indent_active(true, &ctx);
                }
                if item(ui, "Decrease Indent", "", has_editor) {
                    self.indent_active(false, &ctx);
                }
                if item(ui, "Auto Format", "Ctrl+T", has_editor) {
                    self.auto_format_active(&ctx);
                }
                ui.separator();
                if item(ui, "Find", "Ctrl+F", has_editor) {
                    self.open_find(false, &ctx);
                }
                if item(ui, "Replace", "Ctrl+H", has_editor) {
                    self.open_find(true, &ctx);
                }
                if item(ui, "Find Next", "F3", has_editor) {
                    self.find_step(true, &ctx);
                }
                if item(ui, "Find Previous", "Shift+F3", has_editor) {
                    self.find_step(false, &ctx);
                }
                ui.separator();
                if item(ui, "Increase Font Size", "Ctrl+=", true) {
                    self.zoom_editor(1.0, &ctx);
                }
                if item(ui, "Decrease Font Size", "Ctrl+-", true) {
                    self.zoom_editor(-1.0, &ctx);
                }
            });

            // ---------------- Sketch -----------------------------------
            ui.menu_button("Sketch", |ui| {
                ui.set_min_width(260.0);
                if item(ui, "Verify/Compile", "Ctrl+R", can_build) {
                    ui.close();
                    self.start_verify(false, false, &ctx);
                }
                if item(ui, "Verify/Compile (Clean)", "Ctrl+Shift+R", can_build) {
                    ui.close();
                    self.start_verify(true, false, &ctx);
                }
                if item(ui, "Upload", "Ctrl+U", can_build) {
                    ui.close();
                    self.start_upload(false, &ctx);
                }
                if item(ui, "Upload Using Programmer", "Ctrl+Shift+U", can_build) {
                    ui.close();
                    self.start_upload(true, &ctx);
                }
                if item(ui, "Export Compiled Binary", "Ctrl+Alt+S", can_build) {
                    ui.close();
                    self.export_binaries(&ctx);
                }
                ui.separator();
                // Include Library
                let installed = self.libraries.installed.clone();
                ui.menu_button(submenu_label("Include Library"), |ui| {
                    ui.set_min_width(240.0);
                    if item(ui, "Manage Libraries...", "Ctrl+Shift+I", true) {
                        ui.close();
                        self.show_sidebar_view(SidebarView::Libraries, &ctx);
                    }
                    ui.separator();
                    if installed.is_empty() {
                        ui.add_enabled(false, Button::new("No libraries installed"));
                        if has_cli && !self.libraries.loading_installed {
                            if item(ui, "Refresh Installed Libraries", "", true) {
                                ui.close();
                                self.refresh_installed_libraries(&ctx);
                            }
                        }
                    }
                    for lib in &installed {
                        let header = lib.include_header();
                        let label = format!("{}  ({header})", lib.name);
                        if ui
                            .add_enabled(has_editor, Button::new(submenu_label(&label)))
                            .on_hover_text(format!("Inserts #include <{header}> at the cursor"))
                            .clicked()
                        {
                            ui.close();
                            self.include_library(lib, &ctx);
                        }
                    }
                });
                if item(ui, "Add File...", "", has_sketch) {
                    ui.close();
                    self.add_file_dialog(&ctx);
                }
                if item(ui, "Add .ZIP Library...", "", has_cli) {
                    ui.close();
                    self.add_zip_library_dialog(&ctx);
                }
                ui.separator();
                if item(ui, "Archive Sketch", "", has_sketch && has_cli) {
                    ui.close();
                    self.archive_sketch(&ctx);
                }
                if item(ui, "Show Sketch Folder", "", has_sketch) {
                    ui.close();
                    self.show_sketch_folder();
                }
            });

            // ---------------- Tools ------------------------------------
            ui.menu_button("Tools", |ui| {
                ui.set_min_width(270.0);
                if item(ui, "Auto Format", "Ctrl+T", has_editor) {
                    ui.close();
                    self.auto_format_active(&ctx);
                }
                if item(ui, "Archive Sketch", "", has_sketch && has_cli) {
                    ui.close();
                    self.archive_sketch(&ctx);
                }
                if item(ui, "Manage Libraries...", "Ctrl+Shift+I", true) {
                    ui.close();
                    self.show_sidebar_view(SidebarView::Libraries, &ctx);
                }
                if item(ui, "Serial Monitor", "Ctrl+Shift+M", true) {
                    ui.close();
                    self.toggle_serial_monitor(&ctx);
                }
                if item(ui, "Serial Plotter", "Ctrl+Shift+L", true) {
                    ui.close();
                    self.toggle_serial_plotter(&ctx);
                }
                if item(ui, "Boards Manager...", "Ctrl+Shift+B", true) {
                    ui.close();
                    self.show_sidebar_view(SidebarView::Boards, &ctx);
                }
                ui.separator();

                // Board submenu
                let selected_fqbn = self.boards_config.fqbn().map(str::to_owned);
                let boards = self.boards.clone();
                let board_title = match &self.boards_config.board {
                    Some(b) => format!("Board: \"{}\"", b.name),
                    None => "Board".to_owned(),
                };
                ui.menu_button(submenu_label(&board_title), |ui| {
                    ui.set_min_width(280.0);
                    if item(ui, "Boards Manager...", "Ctrl+Shift+B", true) {
                        ui.close();
                        self.show_sidebar_view(SidebarView::Boards, &ctx);
                    }
                    if item(ui, "Select Other Board and Port...", "", true) {
                        ui.close();
                        self.open_boards_config_dialog(&ctx);
                    }
                    ui.separator();
                    if boards.is_empty() {
                        ui.add_enabled(false, Button::new("No boards installed"));
                    }
                    let current_platform = boards.first().map(|b| b.platform_id.clone());
                    let _ = current_platform;
                    for board in &boards {
                        let selected = selected_fqbn.as_deref() == Some(board.fqbn.as_str());
                        let label = format!("{}  {}", if selected { "●" } else { "○" }, board.name);
                        let resp = ui
                            .add(Button::new(submenu_label(&label)))
                            .on_hover_text(format!("{} — {}", board.fqbn, board.platform_name));
                        if resp.clicked() {
                            ui.close();
                            let port = self.boards_config.port.clone();
                            self.select_board_and_port(Some(board.clone()), port, &ctx);
                        }
                    }
                    ui.separator();
                    if item(ui, "Reload Board Data", "", has_cli) {
                        ui.close();
                        self.refresh_boards(&ctx);
                        if self.cores.loaded {
                            self.refresh_cores(&ctx);
                        }
                        self.notify_info("Board data reloaded", None);
                    }
                    if item(ui, "Get Board Info", "", self.boards_config.board.is_some()) {
                        ui.close();
                        self.show_board_info(&ctx);
                    }
                });

                // Port submenu
                let ports = self.ports.clone();
                let selected_port = self.boards_config.port.as_ref().map(|p| p.address.clone());
                let port_title = match &self.boards_config.port {
                    Some(p) => format!("Port: \"{}\"", p.address),
                    None => "Port".to_owned(),
                };
                ui.menu_button(submenu_label(&port_title), |ui| {
                    ui.set_min_width(280.0);
                    if item(ui, "Select Other Board and Port...", "", true) {
                        ui.close();
                        self.open_boards_config_dialog(&ctx);
                    }
                    ui.separator();
                    if ports.is_empty() {
                        ui.add_enabled(false, Button::new("No ports detected"));
                    }
                    for port in &ports {
                        let selected = selected_port.as_deref() == Some(port.address.as_str());
                        let label = format!(
                            "{} {}  {}",
                            if selected { "●" } else { "○" },
                            port.address,
                            port.board_name
                                .clone()
                                .unwrap_or_else(|| port.protocol_label.clone())
                        );
                        if ui
                            .add(Button::new(submenu_label(&label)))
                            .on_hover_text(format!("{} — {}", port.protocol_label, port.label))
                            .clicked()
                        {
                            ui.close();
                            let mut board = self.boards_config.board.clone();
                            if board.is_none() {
                                if let Some(fqbn) = port.fqbn.as_deref() {
                                    board = self.boards.iter().find(|b| b.fqbn == fqbn).cloned();
                                }
                            }
                            self.select_board_and_port(board, Some(port.clone()), &ctx);
                        }
                    }
                    ui.separator();
                    if item(ui, "Refresh Ports", "", has_cli) {
                        ui.close();
                        self.refresh_boards(&ctx);
                    }
                });

                // Programmer submenu
                const PROGRAMMERS: [(&str, &str); 6] = [
                    ("arduinoasisp", "Arduino as ISP"),
                    ("arduinoisp", "ArduinoISP"),
                    ("usbasp", "USBasp"),
                    ("avrispmkii", "AVRISP mkII"),
                    ("atmel_ice", "Atmel-ICE"),
                    ("stlink", "ST-Link"),
                ];
                let current_prog = self.settings.last_programmer.clone();
                let prog_title = format!(
                    "Programmer: \"{}\"",
                    PROGRAMMERS
                        .iter()
                        .find(|(id, _)| *id == current_prog)
                        .map(|(_, n)| *n)
                        .unwrap_or("Arduino as ISP")
                );
                ui.menu_button(submenu_label(&prog_title), |ui| {
                    ui.set_min_width(220.0);
                    for (id, name) in PROGRAMMERS {
                        let selected = current_prog == id;
                        let label = format!("{} {name}", if selected { "●" } else { "○" });
                        if ui.button(submenu_label(&label)).clicked() {
                            ui.close();
                            self.settings.last_programmer = id.to_owned();
                            self.persist_settings();
                        }
                    }
                });

                if item(
                    ui,
                    "Burn Bootloader",
                    "",
                    has_cli && self.boards_config.board.is_some(),
                ) {
                    ui.close();
                    self.burn_bootloader(&ctx);
                }
            });

            // ---------------- Help ------------------------------------
            ui.menu_button("Help", |ui| {
                ui.set_min_width(240.0);
                if item(ui, "Duino Ride Guide", "", true) {
                    ui.close();
                    let _ = open::that(DUINO_REPO);
                }
                if item(ui, "AI Simulator (MCP) Guide", "", true) {
                    ui.close();
                    let _ = open::that(MCP_GUIDE);
                }
                ui.separator();
                if item(ui, "Getting Started", "", true) {
                    ui.close();
                    let _ = open::that(GETTING_STARTED);
                }
                if item(ui, "Environment", "", true) {
                    ui.close();
                    let _ = open::that(ENVIRONMENT);
                }
                if item(ui, "Troubleshooting", "", true) {
                    ui.close();
                    let _ = open::that(TROUBLESHOOTING);
                }
                if item(ui, "Reference", "", true) {
                    ui.close();
                    let _ = open::that(REFERENCE);
                }
                if item(ui, "Frequently Asked Questions", "", true) {
                    ui.close();
                    let _ = open::that(FAQ);
                }
                if item(ui, "Upstream Website", "", true) {
                    ui.close();
                    let _ = open::that(ARDUINO_CC);
                }
                if item(ui, "Privacy Policy", "", true) {
                    ui.close();
                    let _ = open::that(PRIVACY);
                }
                ui.separator();
                if item(ui, "Upstream Documentation", "", true) {
                    ui.close();
                    let _ = open::that(DOCS);
                }
                ui.separator();
                if item(ui, "About Duino Ride", "", true) {
                    ui.close();
                    self.open_about_dialog();
                }
            });
        });
    }

    pub fn show_board_info(&mut self, ctx: &Context) {
        let (Some(board), Some(_cli)) = (self.boards_config.board.clone(), self.cli.clone()) else {
            self.notify_warning(
                "No board selected",
                Some("Select a board first to see its info.".to_owned()),
            );
            return;
        };
        let port = self.boards_config.port.clone();
        let details = self.board_details.get(&board.fqbn).cloned();
        let mut text = format!("Board: {}\nFQBN: {}", board.name, board.fqbn);
        if let Some(p) = &port {
            text.push_str(&format!("\nPort: {} ({})", p.address, p.protocol_label));
        } else {
            text.push_str("\nPort: (none selected)");
        }
        if let Some(d) = &details {
            text.push_str(&format!("\nPlatform version: {}", d.version));
            if !d.options.is_empty() {
                text.push_str("\nConfiguration:");
                for opt in &d.options {
                    let current = self
                        .boards_config
                        .options
                        .get(&opt.option)
                        .cloned()
                        .unwrap_or_default();
                    let label = opt
                        .values
                        .iter()
                        .find(|v| v.value == current)
                        .map(|v| v.label.clone())
                        .unwrap_or(current);
                    text.push_str(&format!("\n  {}: {}", opt.label, label));
                }
            }
        }
        if details.is_none() {
            self.request_board_details(&board.fqbn, ctx);
        }
        self.notify_info("Board Info", Some(text));
    }
}

/// Helper for dialogs/menus that need a quick Description.
pub fn describe_library(lib: &Library) -> String {
    if lib.sentence.trim().is_empty() {
        lib.name.clone()
    } else {
        lib.sentence.clone()
    }
}
