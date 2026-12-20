//! Application controller: startup, background tasks, events, commands and
//! keyboard shortcuts. UI rendering lives in the sibling modules.

use super::editor;
use super::state::*;
use super::theme::Palette;
use super::ArduinoRideApp;
use crate::cli::{self, Cli, TextOutput};
use crate::examples::{self, ExamplesCatalog};
use crate::migrate;
use crate::model::*;
use crate::settings::{self, Settings, ThemeMode};
use crate::sketches::{self, Sketch, SketchError};
use crate::syntax;
use chrono::Local;
use eframe::egui::{self, Context, Key, KeyboardShortcut, Modifiers, ViewportCommand};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

const OPEN_FILE_LIMIT: u64 = 4 * 1024 * 1024;

impl ArduinoRideApp {
    // ==================================================================
    // Construction & startup
    // ==================================================================

    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        Self::new_with_sketch(cc, None)
    }

    pub fn new_with_sketch(
        cc: &eframe::CreationContext<'_>,
        initial_path: Option<PathBuf>,
    ) -> Self {
        super::fonts::install(&cc.egui_ctx);

        let config_dir = settings::config_dir();
        let _ = fs::create_dir_all(&config_dir);
        let settings_file = config_dir.join("settings.json");
        let settings_existed = settings_file.is_file();
        let mut settings = Settings::load_or_default(&settings_file);

        let unsaved_root = settings::unsaved_sketch_root();
        let _ = fs::create_dir_all(&unsaved_root);

        let external_cli_config = std::env::var("ARDUINO_RIDE_CLI_CONFIG")
            .ok()
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        let cli_config_file = match &external_cli_config {
            Some(path) => PathBuf::from(path),
            None => {
                if !settings.cli_config_file.trim().is_empty() {
                    PathBuf::from(settings.cli_config_file.trim())
                } else {
                    config_dir.join("arduino-cli.yaml")
                }
            }
        };
        if external_cli_config.is_none() {
            if let Some(parent) = cli_config_file.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let _ = cli::write_cli_config_dirs(
                &cli_config_file,
                settings.cli_data_path().as_deref(),
                Some(&settings.sketchbook_path()),
                settings.cli_builtin_libraries_path().as_deref(),
                &settings.additional_urls,
            );
        }

        let system_dark = system_is_dark(&cc.egui_ctx);
        let palette = Palette::for_mode(settings.theme, system_dark);
        palette.apply(&cc.egui_ctx, settings.editor_font_size, 100.0);
        cc.egui_ctx
            .set_zoom_factor((settings.interface_scale / 100.0).clamp(0.75, 2.0));

        let (tx, rx) = mpsc::channel();
        let tree_root = settings.sketchbook_path();
        let _ = fs::create_dir_all(&tree_root);
        let tree = sketches::discover_sketchbook(&tree_root);
        let mut expanded = std::collections::HashSet::new();
        expanded.insert(tree_root.clone());

        // Restore the last board/port selection from settings.
        let restored_board = if settings.last_fqbn.trim().is_empty() {
            None
        } else {
            Some(Board {
                name: settings.last_board_name.clone(),
                fqbn: settings.last_fqbn.clone(),
                ..Default::default()
            })
        };
        let restored_port = if settings.last_port.trim().is_empty() {
            None
        } else {
            Some(Port {
                label: settings.last_port.clone(),
                address: settings.last_port.clone(),
                protocol: "serial".to_owned(),
                protocol_label: "Serial Port".to_owned(),
                ..Default::default()
            })
        };
        let boards_config = BoardsConfig {
            board: restored_board,
            port: restored_port,
            options: settings.last_board_options.clone(),
        };

        let serial = SerialState {
            auto_scroll: settings.serial_autoscroll,
            timestamp: settings.serial_timestamp,
            baud: settings.serial_baud,
            ..Default::default()
        };

        let mut app = Self {
            config_dir: config_dir.clone(),
            settings_file,
            settings: settings.clone(),
            cli_config_file,
            external_cli_config: external_cli_config.is_some(),
            cli: None,
            cli_version: None,
            cli_error: None,
            palette,
            last_system_dark: system_dark,
            last_theme_settings: (
                settings.theme,
                settings.editor_font_size,
                settings.interface_scale,
            ),
            tx,
            rx,
            busy: HashMap::new(),
            now: 0.0,
            next_id: 1,
            toasts: Vec::new(),
            sketch: None,
            open_files: Vec::new(),
            active_tab: None,
            tree,
            tree_root,
            expanded,
            tree_scanned_at: Some(Instant::now()),
            find: FindState::default(),
            sidebar_open: settings.show_sidebar,
            sidebar_view: SidebarView::Sketchbook,
            output: OutputState::default(),
            compiling: false,
            uploading: false,
            boards: Vec::new(),
            ports: Vec::new(),
            boards_config,
            board_details: HashMap::new(),
            details_requested: std::collections::HashSet::new(),
            cli_dump: None,
            boards_loading: false,
            cores: BoardsManagerState::default(),
            libraries: LibraryManagerState::default(),
            search: SearchState::default(),
            examples: ExamplesCatalog::default(),
            examples_loaded: false,
            serial,
            dialog: None,
            window_title: String::new(),
            unsaved_root,
            has_unsaved_choice: false,
            screenshot_counter: 0,
            startup_screenshot_requested: false,
            demo_serial: std::env::var_os("ARDUINO_RIDE_DEMO_SERIAL").is_some(),
            demo_last_emit: 0.0,
        };
        let _ = &mut settings;

        app.detect_cli();
        app.open_initial_sketch(&cc.egui_ctx, initial_path);
        app.refresh_boards(&cc.egui_ctx);
        app.refresh_installed_libraries(&cc.egui_ctx);
        app.refresh_examples(&cc.egui_ctx);
        app.update_title(&cc.egui_ctx);
        if !settings_existed && !app.settings.import_prompt_done {
            app.maybe_show_first_run_setup(&cc.egui_ctx);
        }
        app
    }

    /// Shows the import wizard automatically on first launch when an existing
    /// Arduino IDE / CLI setup is detected.
    fn maybe_show_first_run_setup(&mut self, ctx: &Context) {
        let plan = migrate::discover();
        if plan.has_original_setup || plan.original_install.is_some() {
            self.dialog = Some(Dialog::Setup {
                plan,
                keep_both: true,
                error: None,
            });
        }
        let _ = ctx;
    }

    /// Opens the import wizard manually (File > Import from Arduino IDE...).
    pub fn open_setup_dialog(&mut self) {
        let plan = migrate::discover();
        self.dialog = Some(Dialog::Setup {
            plan,
            keep_both: true,
            error: None,
        });
    }

    /// Applies an import plan, rewrites the managed CLI config and refreshes
    /// all data dependent on directories/cores/libraries.
    pub fn apply_import_plan(
        &mut self,
        plan: &migrate::MigrationPlan,
        ctx: &Context,
    ) -> Result<(), String> {
        let previous_sketchbook = self.settings.sketchbook_dir.clone();
        let current_is_temp_clean = self
            .sketch
            .as_ref()
            .map(|s| s.is_temporary)
            .unwrap_or(false)
            && !self.any_dirty();

        migrate::apply_plan_to_settings(plan, &mut self.settings);
        self.settings.import_prompt_done = true;

        if !self.external_cli_config {
            migrate::sync_cli_config(&self.settings, &self.cli_config_file)
                .map_err(|e| format!("Could not write arduino-cli.yaml: {e}"))?;
        }

        // Sync serial defaults and board/port selection.
        self.serial.auto_scroll = self.settings.serial_autoscroll;
        self.serial.timestamp = self.settings.serial_timestamp;
        self.serial.baud = self.settings.serial_baud;
        let board = if self.settings.last_fqbn.trim().is_empty() {
            None
        } else {
            Some(Board {
                name: if self.settings.last_board_name.trim().is_empty() {
                    self.settings.last_fqbn.clone()
                } else {
                    self.settings.last_board_name.clone()
                },
                fqbn: self.settings.last_fqbn.clone(),
                ..Default::default()
            })
        };
        let port = if self.settings.last_port.trim().is_empty() {
            None
        } else {
            Some(Port {
                address: self.settings.last_port.clone(),
                label: self.settings.last_port.clone(),
                protocol: "serial".to_owned(),
                protocol_label: "Serial Port".to_owned(),
                ..Default::default()
            })
        };
        self.boards_config.board = board;
        self.boards_config.port = port;
        self.boards_config.options = self.settings.last_board_options.clone();
        self.board_details.clear();
        self.details_requested.clear();

        self.apply_theme_now(ctx);
        self.refresh_tree();
        self.cores.loaded = false;
        self.cores.available.clear();
        self.cores.installed.clear();
        self.cores.error = None;
        self.libraries.loaded = false;
        self.libraries.loading_installed = false;
        self.libraries.results.clear();
        self.libraries.last_search_query.clear();
        self.libraries.search_token += 1;
        self.libraries.loading_search = false;
        self.boards_loading = false;
        self.examples_loaded = false;
        self.persist_settings();

        self.refresh_installed_libraries(ctx);
        self.refresh_boards(ctx);
        self.refresh_examples(ctx);
        if self.sidebar_open && self.sidebar_view == SidebarView::Boards {
            self.refresh_cores(ctx);
        }
        if !self.libraries.query.trim().is_empty() {
            let q = self.libraries.query.trim().to_owned();
            self.trigger_library_search(q, ctx);
        }

        // On a fresh install (or whenever an untouched untitled sketch is
        // open), jump straight into the most recent imported sketch.
        if current_is_temp_clean && !self.settings.last_sketch.trim().is_empty() {
            let last = self.settings.last_sketch.clone();
            if let Ok(sketch) = Sketch::load(Path::new(&last)) {
                self.open_sketch_object(sketch, true);
            }
        }
        if previous_sketchbook != self.settings.sketchbook_dir {
            self.refresh_tree();
        }
        self.update_title(ctx);
        Ok(())
    }

    /// Starts uninstalling the original IDE application (never user data).
    pub fn start_uninstall_original(
        &mut self,
        install: migrate::OriginalIdeInstall,
        ctx: &Context,
    ) {
        let toast_id = self.toast_progress(format!("Uninstalling {}...", install.display_name));
        let tx = self.tx.clone();
        let ctx2 = ctx.clone();
        thread::spawn(move || {
            let result = migrate::uninstall_original_ide(&install, true);
            let _ = tx.send(AppEvent::UninstallFinished { toast_id, result });
            ctx2.request_repaint();
        });
    }

    fn detect_cli(&mut self) {
        self.cli = None;
        self.cli_version = None;
        self.cli_error = None;
        let preferred = if self.settings.cli_path.trim().is_empty() {
            None
        } else {
            Some(self.settings.cli_path.trim().to_owned())
        };
        match cli::locate_cli(preferred.as_deref()) {
            Some(path) => {
                let cli = Cli::new(&path).with_config_file(Some(self.cli_config_file.clone()));
                match cli.version() {
                    Ok(v) => {
                        self.cli_version = Some(v);
                        self.cli = Some(cli);
                    }
                    Err(e) => {
                        self.cli_error = Some(e.to_string());
                        // Keep the CLI handle: some commands may still work,
                        // and the error banner explains what happened.
                        self.cli = Some(cli);
                    }
                }
            }
            None => {
                self.cli_error = Some(
                    "arduino-cli was not found. Install Arduino CLI 1.6+ (or Arduino IDE 2.x) or set the CLI path in Preferences."
                        .to_owned(),
                );
            }
        }
    }

    pub fn apply_theme_now(&mut self, ctx: &Context) {
        let sys_dark = system_is_dark(ctx);
        self.last_system_dark = sys_dark;
        self.palette = Palette::for_mode(self.settings.theme, sys_dark);
        self.palette
            .apply(ctx, self.settings.editor_font_size, 100.0);
        ctx.set_zoom_factor((self.settings.interface_scale / 100.0).clamp(0.75, 2.0));
        self.last_theme_settings = (
            self.settings.theme,
            self.settings.editor_font_size,
            self.settings.interface_scale,
        );
    }

    pub fn persist_settings(&mut self) {
        let _ = self.settings.save_to(&self.settings_file);
    }

    pub(crate) fn save_board_settings(&mut self) {
        self.settings.last_fqbn = self
            .boards_config
            .board
            .as_ref()
            .map(|b| b.fqbn.clone())
            .unwrap_or_default();
        self.settings.last_board_name = self
            .boards_config
            .board
            .as_ref()
            .map(|b| b.name.clone())
            .unwrap_or_default();
        self.settings.last_port = self
            .boards_config
            .port
            .as_ref()
            .map(|p| p.address.clone())
            .unwrap_or_default();
        self.settings.last_board_options = self.boards_config.options.clone();
        self.persist_settings();
    }

    fn open_initial_sketch(&mut self, ctx: &Context, initial_path: Option<PathBuf>) {
        // A sketch passed on the command line wins over the last session.
        if let Some(path) = initial_path {
            let dir = if path.is_file() {
                path.parent().map(Path::to_path_buf).unwrap_or(path.clone())
            } else {
                path.clone()
            };
            match Sketch::load(&dir) {
                Ok(sketch) => {
                    self.open_sketch_object(sketch, true);
                    return;
                }
                Err(e) => {
                    self.notify_error(
                        "Could not open the sketch from the command line",
                        Some(e.to_string()),
                    );
                }
            }
        }
        if !self.settings.last_sketch.trim().is_empty() {
            let path = PathBuf::from(self.settings.last_sketch.trim());
            match Sketch::load(&path) {
                Ok(sketch) => {
                    self.open_sketch_object(sketch, true);
                    return;
                }
                Err(_) => {
                    self.settings.last_sketch.clear();
                }
            }
        }
        match sketches::create_untitled_sketch(&self.unsaved_root, None, Local::now()) {
            Ok(sketch) => self.open_sketch_object(sketch, false),
            Err(e) => {
                let _ = ctx;
                self.notify(
                    ToastKind::Error,
                    "Could not create a new sketch",
                    Some(e.to_string()),
                    Some(8.0),
                );
            }
        }
    }

    pub fn update_title(&mut self, ctx: &Context) {
        let title = match &self.sketch {
            Some(s) => {
                let dirty = if self.open_files.iter().any(|f| f.is_dirty()) {
                    " ●"
                } else {
                    ""
                };
                format!("{}{} | Arduino Ride", s.name, dirty)
            }
            None => "Arduino Ride".to_owned(),
        };
        if title != self.window_title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.window_title = title;
        }
    }

    pub fn shutdown(&mut self) {
        self.stop_connection();
        self.persist_settings();
    }

    /// F12 saves a screenshot into `<config>/screenshots/`. Setting
    /// `ARDUINO_RIDE_SCREENSHOT_ON_START` to a file path captures the first
    /// frame automatically and exits (useful for smoke tests and docs).
    fn auto_screenshot(&mut self, ctx: &egui::Context) {
        if !self.startup_screenshot_requested {
            if let Ok(path) = std::env::var("ARDUINO_RIDE_SCREENSHOT_ON_START") {
                let path = path.trim().to_owned();
                if !path.is_empty() && self.now > 1.2 {
                    self.startup_screenshot_requested = true;
                    let out = PathBuf::from(path);
                    ctx.request_screenshot(move |image| {
                        if save_screenshot(&out, &image) {
                            eprintln!("screenshot saved: {}", out.display());
                            std::process::exit(0);
                        }
                    });
                    return;
                }
            }
        }
        if ctx.input(|i| i.key_pressed(Key::F12)) {
            self.screenshot_counter += 1;
            let path = self
                .config_dir
                .join("screenshots")
                .join(format!("screenshot-{:02}.png", self.screenshot_counter));
            let out = path.clone();
            ctx.request_screenshot(move |image| {
                if save_screenshot(&out, &image) {
                    eprintln!("screenshot saved: {}", out.display());
                }
            });
            if std::env::var_os("ARDUINO_RIDE_HIDE_SHOT_TOAST").is_none() {
                self.notify_info(
                    "Screenshot saved",
                    Some(path.to_string_lossy().into_owned()),
                );
            }
        }
    }

    // ==================================================================
    // Toasts
    // ==================================================================

    pub fn new_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub fn notify(
        &mut self,
        kind: ToastKind,
        title: impl Into<String>,
        detail: Option<String>,
        ttl: Option<f64>,
    ) -> u64 {
        let id = self.new_id();
        self.toasts.push(Toast {
            id,
            kind,
            title: title.into(),
            detail,
            created: self.now,
            ttl,
        });
        if self.toasts.len() > 8 {
            let overflow = self.toasts.len() - 8;
            self.toasts.drain(0..overflow);
        }
        id
    }

    pub fn notify_info(&mut self, title: impl Into<String>, detail: Option<String>) -> u64 {
        self.notify(ToastKind::Info, title, detail, Some(4.0))
    }

    pub fn notify_success(&mut self, title: impl Into<String>, detail: Option<String>) -> u64 {
        self.notify(ToastKind::Success, title, detail, Some(4.5))
    }

    pub fn notify_warning(&mut self, title: impl Into<String>, detail: Option<String>) -> u64 {
        self.notify(ToastKind::Warning, title, detail, Some(6.0))
    }

    pub fn notify_error(&mut self, title: impl Into<String>, detail: Option<String>) -> u64 {
        self.notify(ToastKind::Error, title, detail, Some(9.0))
    }

    pub fn dismiss_toast(&mut self, id: u64) {
        self.toasts.retain(|t| t.id != id);
    }

    pub fn toast_progress(&mut self, title: impl Into<String>) -> u64 {
        self.notify(ToastKind::Progress, title, None, None)
    }

    // ==================================================================
    // Sketchbook, examples, libraries and boards refresh
    // ==================================================================

    pub fn refresh_tree(&mut self) {
        self.tree_root = self.settings.sketchbook_path();
        let _ = fs::create_dir_all(&self.tree_root);
        self.tree = sketches::discover_sketchbook(&self.tree_root);
        self.tree_scanned_at = Some(Instant::now());
    }

    pub fn refresh_boards(&mut self, ctx: &Context) {
        if self.boards_loading {
            return;
        }
        let Some(cli) = self.cli.clone() else {
            return;
        };
        self.boards_loading = true;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        thread::spawn(move || {
            let boards = cli.board_listall().map_err(|e| e.to_string());
            let ports = cli.board_list().map_err(|e| e.to_string());
            let config = cli.config_dump().ok();
            let _ = tx.send(AppEvent::BoardsRefreshed {
                boards,
                ports,
                config,
            });
            ctx.request_repaint();
        });
    }

    pub fn refresh_installed_libraries(&mut self, ctx: &Context) {
        if self.libraries.loading_installed {
            return;
        }
        let Some(cli) = self.cli.clone() else {
            return;
        };
        self.libraries.loading_installed = true;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        thread::spawn(move || {
            let result = cli.lib_list().map_err(|e| e.to_string());
            let _ = tx.send(AppEvent::LibrariesRefreshed { result });
            ctx.request_repaint();
        });
    }

    pub fn ensure_cores_loaded(&mut self, ctx: &Context) {
        if self.cores.loaded || self.cores.loading {
            return;
        }
        self.refresh_cores(ctx);
    }

    pub fn refresh_cores(&mut self, ctx: &Context) {
        let Some(cli) = self.cli.clone() else {
            self.cores.loaded = true;
            self.cores.error = Some(self.cli_missing_message());
            return;
        };
        if self.cores.loading {
            return;
        }
        self.cores.loading = true;
        self.cores.error = None;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        thread::spawn(move || {
            let result = (|| -> Result<(Vec<CorePlatform>, Vec<CorePlatform>), String> {
                let installed = cli.core_list().map_err(|e| e.to_string())?;
                let available = match cli.core_search("") {
                    Ok(list) => list,
                    Err(_) => installed.clone(),
                };
                Ok((available, installed))
            })();
            let _ = tx.send(AppEvent::CoresRefreshed { result });
            ctx.request_repaint();
        });
    }

    pub fn refresh_examples(&mut self, ctx: &Context) {
        let builtin = sketches::builtin_examples_dir();
        let user_libs = self.settings.sketchbook_path().join("libraries");
        let cli = self.cli.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let dump_data_dir = self.cli_dump.as_ref().map(|d| d.data_dir.clone());
        thread::spawn(move || {
            let data_dir = if let Some(d) = dump_data_dir {
                Some(d)
            } else if let Some(cli) = cli {
                cli.config_dump().ok().map(|d| d.data_dir)
            } else {
                None
            };
            let catalog =
                examples::load_catalog(builtin.as_deref(), data_dir.as_deref(), Some(&user_libs));
            let _ = tx.send(AppEvent::ExamplesRefreshed(catalog));
            ctx.request_repaint();
        });
    }

    pub fn request_board_details(&mut self, fqbn: &str, ctx: &Context) {
        if fqbn.trim().is_empty()
            || self.board_details.contains_key(fqbn)
            || self.details_requested.contains(fqbn)
        {
            return;
        }
        let Some(cli) = self.cli.clone() else {
            return;
        };
        self.details_requested.insert(fqbn.to_owned());
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let fqbn_owned = fqbn.to_owned();
        thread::spawn(move || {
            let result = cli.board_details(&fqbn_owned).map_err(|e| e.to_string());
            let _ = tx.send(AppEvent::BoardDetails {
                fqbn: fqbn_owned,
                result,
            });
            ctx.request_repaint();
        });
    }

    pub fn cli_missing_message(&self) -> String {
        self.cli_error.clone().unwrap_or_else(|| {
            "arduino-cli was not found. Install Arduino CLI 1.6+ or set its path in Preferences.".to_owned()
        })
    }

    fn reconcile_boards_config(&mut self, ctx: &Context) {
        let prev_fqbn = self.boards_config.fqbn().map(str::to_owned);
        let prev_port = self.boards_config.port.as_ref().map(|p| p.address.clone());

        // Refresh the selected board from the installed board catalog.
        if let Some(selected) = self.boards_config.board.clone() {
            if let Some(fresh) = self
                .boards
                .iter()
                .find(|b| b.fqbn == selected.fqbn)
                .cloned()
            {
                self.boards_config.board = Some(fresh);
            } else {
                // The board's platform is not installed anymore.
                self.boards_config.board = None;
                self.boards_config.options.clear();
            }
        }
        // Refresh the selected port from the detected port list.
        if let Some(selected) = self.boards_config.port.clone() {
            if let Some(fresh) = self
                .ports
                .iter()
                .find(|p| p.address == selected.address)
                .cloned()
            {
                self.boards_config.port = Some(fresh);
            }
        }
        // Auto-select a board/port when a supported board is plugged in and
        // nothing is selected yet.
        if self.boards_config.board.is_none() && self.boards_config.port.is_none() {
            for port in &self.ports {
                if let Some(fqbn) = port.fqbn.as_deref() {
                    if let Some(board) = self.boards.iter().find(|b| b.fqbn == fqbn).cloned() {
                        self.boards_config.board = Some(board);
                        self.boards_config.port = Some(port.clone());
                        self.boards_config.options.clear();
                        break;
                    }
                }
            }
        }
        // If only the port was cleared/missing and the saved board still has a
        // detected port, attach it.
        if self.boards_config.port.is_none() {
            if let Some(fqbn) = self.boards_config.fqbn().map(str::to_owned) {
                if let Some(port) = self
                    .ports
                    .iter()
                    .find(|p| p.fqbn.as_deref() == Some(fqbn.as_str()))
                    .cloned()
                {
                    self.boards_config.port = Some(port);
                }
            }
        }

        let new_fqbn = self.boards_config.fqbn().map(str::to_owned);
        if prev_fqbn != new_fqbn {
            self.boards_config.options.clear();
        }
        if let Some(fqbn) = new_fqbn.clone() {
            self.request_board_details(&fqbn, ctx);
            self.apply_option_defaults(&fqbn);
        }
        let new_port = self.boards_config.port.as_ref().map(|p| p.address.clone());
        self.save_board_settings();
        if prev_port != new_port && (self.serial.monitor_requested || self.serial.plotter_requested)
        {
            self.sync_serial(ctx);
        }
    }

    /// Ensures board options are a valid subset of the board's options; fills
    /// missing or invalid options with the defaults reported by the CLI.
    pub(crate) fn apply_option_defaults(&mut self, fqbn: &str) {
        let Some(details) = self.board_details.get(fqbn).cloned() else {
            return;
        };
        let mut options = BTreeMap::new();
        for opt in &details.options {
            let current = self.boards_config.options.get(&opt.option);
            let valid = current.filter(|v| opt.values.iter().any(|x| &x.value == *v));
            let chosen = valid
                .cloned()
                .or_else(|| {
                    opt.values
                        .iter()
                        .find(|v| v.selected)
                        .map(|v| v.value.clone())
                })
                .or_else(|| opt.values.first().map(|v| v.value.clone()));
            if let Some(value) = chosen {
                options.insert(opt.option.clone(), value);
            }
        }
        self.boards_config.options = options;
    }

    // ==================================================================
    // Event handling
    // ==================================================================

    pub fn on_logic(&mut self, ctx: &egui::Context) {
        self.now = ctx.input(|i| i.time);

        // Follow OS theme when "System" is selected.
        let sys_dark = system_is_dark(ctx);
        if (self.settings.theme == ThemeMode::System && sys_dark != self.last_system_dark)
            || self.last_theme_settings
                != (
                    self.settings.theme,
                    self.settings.editor_font_size,
                    self.settings.interface_scale,
                )
        {
            self.apply_theme_now(ctx);
        }

        while let Ok(event) = self.rx.try_recv() {
            self.handle_event(event, ctx);
        }

        // Debounced library search.
        if self.sidebar_open && self.sidebar_view == SidebarView::Libraries {
            if let Some(since) = self.libraries.pending_since {
                if since.elapsed() >= Duration::from_millis(380) {
                    let q = self.libraries.query.trim().to_owned();
                    self.trigger_library_search(q, ctx);
                }
            }
        }

        // Expire toasts.
        let now = self.now;
        self.toasts.retain(|t| !t.expired(now));

        self.handle_shortcuts(ctx);
        self.update_title(ctx);
        self.auto_screenshot(ctx);

        // Developer/demo hook: simulate a sensor stream for the Serial Monitor
        // and Serial Plotter when no board is attached.
        if self.demo_serial && (self.serial.monitor_requested || self.serial.plotter_requested) {
            if self.now - self.demo_last_emit >= 0.25 {
                self.demo_last_emit = self.now;
                let t = self.now as f64;
                let temp = 23.5 + 2.5 * (t * 0.9).sin() + 0.4 * (t * 3.1).sin();
                let hum = 55.0 + 12.0 * (t * 0.6 + 1.2).cos();
                let line = format!("temp:{temp:.2}, hum:{hum:.2}");
                self.serial.status = "Simulated data stream".to_owned();
                self.ingest_serial_data(&format!("{line}\n"));
            }
            ctx.request_repaint_after(Duration::from_millis(120));
        }

        // Track window size for the next launch.
        let size = ctx.content_rect().size();
        if size.x > 200.0 && size.y > 200.0 {
            self.settings.window_width = size.x;
            self.settings.window_height = size.y;
        }

        if self.compiling
            || self.uploading
            || !self.busy.is_empty()
            || !self.toasts.is_empty()
            || self.libraries.pending_since.is_some()
            || self.cores.loading
            || self.boards_loading
            || self.libraries.loading_search
            || self.libraries.loading_installed
        {
            ctx.request_repaint_after(Duration::from_millis(80));
        }
    }

    fn handle_event(&mut self, event: AppEvent, ctx: &Context) {
        match event {
            AppEvent::BoardsRefreshed {
                boards,
                ports,
                config,
            } => {
                self.boards_loading = false;
                if let Some(cfg) = config {
                    self.cli_dump = Some(cfg);
                }
                match boards {
                    Ok(list) => self.boards = list,
                    Err(e) => {
                        self.notify_error("Failed to load boards", Some(e.to_string()));
                    }
                }
                match ports {
                    Ok(list) => self.ports = list,
                    Err(e) => {
                        self.notify_warning("Failed to detect ports", Some(e.to_string()));
                    }
                }
                self.reconcile_boards_config(ctx);
            }
            AppEvent::BoardDetails { fqbn, result } => {
                self.details_requested.remove(&fqbn);
                match result {
                    Ok(details) => {
                        self.board_details.insert(fqbn.clone(), details.clone());
                        if self.boards_config.fqbn() == Some(fqbn.as_str()) {
                            self.apply_option_defaults(&fqbn);
                            self.save_board_settings();
                        }
                        if let Some(Dialog::BoardsConfig {
                            draft,
                            details: dialog_details,
                            loading_details,
                            error,
                        }) = self.dialog.as_mut()
                        {
                            if draft.fqbn() == Some(fqbn.as_str()) {
                                apply_details_to_draft(draft, &details);
                                *dialog_details = Some(details);
                                *loading_details = false;
                                *error = None;
                            }
                        }
                    }
                    Err(e) => {
                        if let Some(Dialog::BoardsConfig {
                            draft,
                            loading_details,
                            error,
                            ..
                        }) = self.dialog.as_mut()
                        {
                            if draft.fqbn() == Some(fqbn.as_str()) {
                                *loading_details = false;
                                *error = Some(e.to_string());
                            }
                        }
                    }
                }
            }
            AppEvent::CoresRefreshed { result } => {
                self.cores.loading = false;
                match result {
                    Ok((available, installed)) => {
                        let installed_map: HashMap<String, CorePlatform> = installed
                            .iter()
                            .map(|c| (c.id.clone(), c.clone()))
                            .collect();
                        let mut merged: Vec<CorePlatform> = available
                            .into_iter()
                            .map(|mut c| {
                                if let Some(inst) = installed_map.get(&c.id) {
                                    if inst.installed_version.is_some() {
                                        c.installed_version = inst.installed_version.clone();
                                    }
                                    if c.name.is_empty() {
                                        c.name = inst.name.clone();
                                    }
                                }
                                c
                            })
                            .collect();
                        for inst in &installed {
                            if !merged.iter().any(|c| c.id == inst.id) {
                                merged.push(inst.clone());
                            }
                        }
                        self.cores.available = merged;
                        self.cores.installed = installed;
                        self.cores.loaded = true;
                        self.cores.error = None;
                    }
                    Err(e) => {
                        self.cores.loaded = true;
                        self.cores.error = Some(e);
                    }
                }
            }
            AppEvent::CoresInstalledRefreshed { result } => {
                if let Ok(installed) = result {
                    self.cores.installed = installed;
                }
            }
            AppEvent::LibrariesRefreshed { result } => {
                self.libraries.loading_installed = false;
                self.libraries.loaded = true;
                match result {
                    Ok(installed) => {
                        self.libraries.installed = installed;
                        self.libraries.error = None;
                        self.merge_installed_into_results();
                    }
                    Err(e) => {
                        self.libraries.error = Some(e);
                    }
                }
            }
            AppEvent::LibrarySearchFinished {
                query,
                token,
                result,
            } => {
                if token != self.libraries.search_token {
                    return;
                }
                self.libraries.loading_search = false;
                if query.trim().is_empty() {
                    return;
                }
                self.libraries.last_search_query = query;
                match result {
                    Ok(libs) => {
                        self.libraries.results = libs;
                        self.merge_installed_into_results();
                        self.libraries.error = None;
                    }
                    Err(e) => {
                        self.libraries.results.clear();
                        self.libraries.error = Some(e);
                    }
                }
            }
            AppEvent::CompileFinished {
                clean,
                export,
                sketch_dir,
                toast_id,
                result,
            } => self.finish_compile(clean, export, sketch_dir, toast_id, result),
            AppEvent::UploadFinished {
                sketch_dir,
                toast_id,
                result,
            } => self.finish_upload(sketch_dir, toast_id, result),
            AppEvent::ArchiveFinished {
                archive,
                toast_id,
                result,
            } => {
                self.dismiss_toast(toast_id);
                match result {
                    Ok(out) if out.success => {
                        self.notify_success(
                            "Sketch archived",
                            Some(archive.to_string_lossy().into_owned()),
                        );
                    }
                    Ok(out) => {
                        let log = out.log_text();
                        self.output.text = log.clone();
                        self.output.visible = true;
                        self.output.tab = BottomTab::Output;
                        self.notify_error(
                            "Failed to archive sketch",
                            Some(last_line_or(&log, "Archive failed")),
                        );
                    }
                    Err(e) => {
                        self.output.text = e.clone();
                        self.output.visible = true;
                        self.output.tab = BottomTab::Output;
                        self.notify_error("Failed to archive sketch", Some(e));
                    }
                }
            }
            AppEvent::UninstallFinished { toast_id, result } => {
                self.dismiss_toast(toast_id);
                match result {
                    Ok(message) => {
                        self.notify_success("Arduino IDE uninstalled", Some(message));
                    }
                    Err(message) => {
                        self.notify_error("Could not uninstall Arduino IDE", Some(message));
                    }
                }
            }
            AppEvent::TaskFinished {
                key,
                toast_id,
                kind,
                target,
                result,
            } => self.finish_task(key, toast_id, kind, target, result, ctx),
            AppEvent::ExamplesRefreshed(catalog) => {
                self.examples = catalog;
                self.examples_loaded = true;
            }
            AppEvent::SerialData { generation, text } => {
                if generation == self.serial.generation {
                    self.ingest_serial_data(&text);
                }
            }
            AppEvent::SerialError { generation, text } => {
                if generation == self.serial.generation {
                    let line = text.trim().to_owned();
                    if !line.is_empty() && self.serial.status != line {
                        self.serial.status = line.clone();
                        self.serial.lines.push(format!("Error: {line}"));
                        if self.serial.lines.len() > 5000 {
                            let drop = self.serial.lines.len() - 5000;
                            self.serial.lines.drain(0..drop);
                        }
                        self.notify_error("Serial connection error", Some(line));
                    }
                }
            }
            AppEvent::SerialStopped { generation } => {
                if generation == self.serial.generation {
                    self.serial.connected = false;
                    self.serial.child = None;
                    self.serial.stdin = None;
                    self.serial.status = "Disconnected.".to_owned();
                }
            }
        }
    }

    fn merge_installed_into_results(&mut self) {
        let installed = self.libraries.installed.clone();
        for lib in &mut self.libraries.results {
            if let Some(inst) = installed
                .iter()
                .find(|i| i.name.eq_ignore_ascii_case(&lib.name))
            {
                lib.installed_version = inst.installed_version.clone();
                lib.install_dir = inst.install_dir.clone();
                lib.provides_includes = inst.provides_includes.clone();
                if lib.latest_version.is_none() {
                    lib.latest_version = inst.latest_version.clone();
                }
            } else {
                lib.installed_version = None;
            }
        }
        if let Some(sel) = self.dialog.as_mut() {
            let _ = sel;
        }
    }

    // ==================================================================
    // Sketch opening/saving
    // ==================================================================

    pub fn any_dirty(&self) -> bool {
        self.open_files.iter().any(|f| f.is_dirty())
    }

    pub fn open_sketch_object(&mut self, sketch: Sketch, add_recent: bool) {
        let old_temp = self
            .sketch
            .as_ref()
            .filter(|s| s.is_temporary)
            .map(|s| s.dir.clone());

        self.open_files.clear();
        let mut files = sketch.ino_files();
        if files.is_empty() {
            files.push(sketch.main_file.clone());
        }
        for path in files {
            if let Some(file) = self.read_open_file(&path) {
                self.open_files.push(file);
            }
        }
        if self.open_files.is_empty() {
            let content = fs::read_to_string(&sketch.main_file).unwrap_or_default();
            self.open_files
                .push(OpenFile::new(sketch.main_file.clone(), content));
        }
        self.active_tab = Some(0);
        self.find.open = false;
        self.find.active_index = None;
        self.output.diagnostics.clear();
        self.output.memory.clear();
        self.output.busy_label = None;
        self.search.results.clear();
        self.search.searched_query.clear();

        if add_recent && !sketch.is_temporary {
            self.settings.add_recent(&sketch.dir);
            self.settings.last_sketch = sketch.dir.to_string_lossy().into_owned();
            // Expand ancestors so the opened sketch is visible in the tree.
            let mut anc = sketch.dir.parent();
            while let Some(p) = anc {
                self.expanded.insert(p.to_path_buf());
                if p == self.tree_root {
                    break;
                }
                anc = p.parent();
            }
            self.refresh_tree();
        }
        let old_dir = self.sketch.as_ref().map(|s| s.dir.clone());
        self.sketch = Some(sketch);
        if let Some(temp) = old_temp {
            if Some(&temp) != old_dir.as_ref()
                && self.sketch.as_ref().map(|s| &s.dir) != Some(&temp)
            {
                let _ = fs::remove_dir_all(temp);
            }
        }
        self.persist_settings();
        for file in &mut self.open_files {
            file.goto_line = Some(1);
        }
    }

    fn read_open_file(&mut self, path: &Path) -> Option<OpenFile> {
        let meta = fs::metadata(path).ok()?;
        if !meta.is_file() {
            return None;
        }
        if meta.len() > OPEN_FILE_LIMIT {
            self.notify_warning(
                "File is too large to open in the editor",
                Some(format!(
                    "{} is larger than {} MB",
                    path.file_name()
                        .map(|n| n.to_string_lossy())
                        .unwrap_or_default(),
                    OPEN_FILE_LIMIT / (1024 * 1024)
                )),
            );
            return None;
        }
        let bytes = fs::read(path).ok()?;
        let content = String::from_utf8_lossy(&bytes).into_owned();
        // Reject binary files that happen to be small.
        if content.contains('\0') {
            self.notify_warning(
                "Binary files cannot be edited",
                Some(
                    path.file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                ),
            );
            return None;
        }
        Some(OpenFile::new(path.to_path_buf(), content))
    }

    /// Opens `path` in an editor tab (if not already open) and activates it.
    pub fn open_file_tab(&mut self, path: &Path) -> bool {
        let canon = sketches::clean_path(path);
        if let Some(idx) = self
            .open_files
            .iter()
            .position(|f| paths_same(&f.path, &canon))
        {
            self.active_tab = Some(idx);
            return true;
        }
        match self.read_open_file(&canon) {
            Some(file) => {
                self.open_files.push(file);
                self.active_tab = Some(self.open_files.len() - 1);
                true
            }
            None => false,
        }
    }

    pub fn active_file(&self) -> Option<&OpenFile> {
        self.active_tab.and_then(|i| self.open_files.get(i))
    }

    pub fn active_file_mut(&mut self) -> Option<&mut OpenFile> {
        let i = self.active_tab?;
        self.open_files.get_mut(i)
    }

    /// Writes dirty buffers to their current files on disk. Does not clear
    /// the dirty flag (an unsaved sketch stays unsaved).
    pub fn flush_buffers_to_disk(&mut self) {
        let mut failures: Vec<String> = Vec::new();
        for file in &mut self.open_files {
            if file.is_dirty() {
                if let Err(e) = sketches::save_text_file(&file.path, &file.content) {
                    failures.push(format!("{}: {e}", file.file_name()));
                }
            }
        }
        for msg in failures {
            self.notify_error("Failed to write file", Some(msg));
        }
    }

    /// Saves one tab. Returns false on I/O failure.
    pub fn save_file_index(&mut self, index: usize) -> bool {
        let Some(file) = self.open_files.get_mut(index) else {
            return false;
        };
        if !file.is_dirty() {
            return true;
        }
        match sketches::save_text_file(&file.path, &file.content) {
            Ok(()) => {
                file.saved_content = file.content.clone();
                true
            }
            Err(e) => {
                let name = file.file_name();
                self.notify_error("Failed to save file", Some(format!("{name}: {e}")));
                false
            }
        }
    }

    /// File > Save. For temporary (unsaved) sketches this opens Save As.
    pub fn save_active(&mut self, ctx: &Context) -> bool {
        let Some(sketch) = self.sketch.clone() else {
            return false;
        };
        if sketch.is_temporary {
            return self.save_as(ctx);
        }
        let Some(idx) = self.active_tab else {
            return false;
        };
        let ok = self.save_file_index(idx);
        if ok {
            self.update_title(ctx);
            let name = self.open_files[idx].file_name();
            self.notify_info(format!("{name} saved"), None);
        }
        ok
    }

    /// Writes all dirty buffers for a saved sketch. Returns false on failure.
    pub fn save_all_dirty(&mut self) -> bool {
        if self
            .sketch
            .as_ref()
            .map(|s| s.is_temporary)
            .unwrap_or(false)
        {
            self.flush_buffers_to_disk();
            return true;
        }
        let mut ok = true;
        for i in 0..self.open_files.len() {
            if self.open_files[i].is_dirty() && !self.save_file_index(i) {
                ok = false;
                break;
            }
        }
        ok
    }

    /// Save As flow. Returns true if the sketch was saved/copied.
    pub fn save_as(&mut self, ctx: &Context) -> bool {
        let Some(sketch) = self.sketch.clone() else {
            return false;
        };
        self.flush_buffers_to_disk();
        let default_dir = self.settings.sketchbook_path();
        let file_name = format!("{}.ino", sketch.name);
        let picked = rfd::FileDialog::new()
            .set_title("Save Sketch As")
            .set_directory(&default_dir)
            .set_file_name(&file_name)
            .add_filter("Arduino sketch", &["ino"])
            .save_file();
        let Some(mut dest) = picked else {
            return false;
        };
        if dest
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("ino"))
            != Some(true)
        {
            if dest.extension().is_none() {
                dest.set_extension("ino");
            }
        }
        match sketches::save_sketch_as(&sketch, &dest) {
            Ok(new_sketch) => {
                // Re-point tabs from the old folder to the new folder.
                let old_dir = sketch.dir.clone();
                let new_dir = new_sketch.dir.clone();
                for file in &mut self.open_files {
                    if let Ok(rel) = file.path.strip_prefix(&old_dir) {
                        let new_path = new_dir.join(rel);
                        file.path = new_path;
                        // Everything currently in the buffers was flushed.
                        file.saved_content = file.content.clone();
                    }
                }
                if let Some(file) = self.open_files.first() {
                    // Ensure the main tab points at the new main file even if renamed.
                    if file.path.extension().map(|e| e == "ino").unwrap_or(false) {
                        // already mapped by relative path
                    }
                }
                let _ = &new_sketch;
                self.settings.add_recent(&new_sketch.dir);
                self.settings.last_sketch = new_sketch.dir.to_string_lossy().into_owned();
                self.open_sketch_object(new_sketch.clone(), true);
                self.notify_success("Sketch saved", Some(new_sketch.name.clone()));
                self.update_title(ctx);
                true
            }
            Err(SketchError::AlreadyExists(path)) => {
                self.notify_error(
                    "A sketch already exists at that location",
                    Some(path.to_string_lossy().into_owned()),
                );
                false
            }
            Err(e) => {
                self.notify_error("Could not save sketch", Some(e.to_string()));
                false
            }
        }
    }

    pub fn open_sketch_dir(&mut self, dir: &Path, ctx: &Context) {
        match Sketch::load(dir) {
            Ok(sketch) => {
                self.open_sketch_object(sketch, true);
                self.update_title(ctx);
            }
            Err(e) => {
                self.notify_error("Cannot open sketch", Some(e.to_string()));
            }
        }
    }

    pub fn open_example_now(&mut self, example_dir: &Path, ctx: &Context) {
        match sketches::open_example_copy(example_dir, &self.unsaved_root) {
            Ok(sketch) => {
                self.open_sketch_object(sketch, false);
                self.notify_info(
                    "Example opened",
                    Some("Use File > Save As to keep your changes in the sketchbook.".to_owned()),
                );
                self.update_title(ctx);
            }
            Err(e) => {
                self.notify_error("Could not open example", Some(e.to_string()));
            }
        }
    }

    pub fn create_new_untitled(&mut self, ctx: &Context) {
        match sketches::create_untitled_sketch(&self.unsaved_root, None, Local::now()) {
            Ok(sketch) => {
                self.open_sketch_object(sketch, false);
                self.update_title(ctx);
            }
            Err(e) => {
                self.notify_error("Could not create a new sketch", Some(e.to_string()));
            }
        }
    }

    // ==================================================================
    // Dirty-checked actions (opening, closing, quitting)
    // ==================================================================

    /// Runs `action` immediately, or asks to save/discard unsaved changes first.
    pub fn request_action(&mut self, action: PendingAction, ctx: &Context) {
        if self.any_dirty() && !matches!(action, PendingAction::None) {
            self.dialog = Some(Dialog::Unsaved { action });
            return;
        }
        self.perform_action(action, ctx);
    }

    pub fn perform_action(&mut self, action: PendingAction, ctx: &Context) {
        match action {
            PendingAction::NewSketch => self.create_new_untitled(ctx),
            PendingAction::OpenSketch(dir) => self.open_sketch_dir(&dir, ctx),
            PendingAction::OpenExample(dir) => self.open_example_now(&dir, ctx),
            PendingAction::CloseSketch => self.close_sketch(ctx),
            PendingAction::CloseTab(index) => self.close_tab(index),
            PendingAction::Quit => {
                self.settings.window_width = self.settings.window_width.max(640.0);
                self.persist_settings();
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            PendingAction::None => {}
        }
    }

    fn close_sketch(&mut self, ctx: &Context) {
        let old_temp = self
            .sketch
            .as_ref()
            .filter(|s| s.is_temporary)
            .map(|s| s.dir.clone());
        self.sketch = None;
        self.open_files.clear();
        self.active_tab = None;
        self.find.open = false;
        self.output.visible = false;
        self.output.diagnostics.clear();
        self.output.memory.clear();
        self.output.text.clear();
        if let Some(dir) = old_temp {
            let _ = fs::remove_dir_all(dir);
        }
        self.settings.last_sketch.clear();
        self.persist_settings();
        self.update_title(ctx);
    }

    pub fn close_tab(&mut self, index: usize) {
        if index >= self.open_files.len() {
            return;
        }
        self.open_files.remove(index);
        self.find.active_index = None;
        match self.active_tab {
            Some(active) if active == index => {
                if self.open_files.is_empty() {
                    self.active_tab = None;
                } else {
                    self.active_tab = Some(active.min(self.open_files.len() - 1));
                }
            }
            Some(active) if active > index => self.active_tab = Some(active - 1),
            _ => {}
        }
    }

    pub fn close_active_tab(&mut self, ctx: &Context) {
        let Some(index) = self.active_tab else {
            return;
        };
        self.request_action(PendingAction::CloseTab(index), ctx);
    }

    // ==================================================================
    // Board config & dialog helpers
    // ==================================================================

    pub fn open_boards_config_dialog(&mut self, ctx: &Context) {
        // Reset the board search filter each time the dialog opens.
        ctx.memory_mut(|m| {
            m.data
                .remove::<String>(egui::Id::unique("boards-dialog-filter"));
            m.data
                .insert_temp(egui::Id::unique("boards-dialog-scroll-selected"), true);
        });
        let draft = self.boards_config.clone();
        let details = draft
            .fqbn()
            .and_then(|f| self.board_details.get(f).cloned());
        if let Some(f) = draft.fqbn() {
            self.request_board_details(f, ctx);
        }
        self.dialog = Some(Dialog::BoardsConfig {
            draft,
            details,
            loading_details: false,
            error: None,
        });
    }

    pub fn select_board_and_port(
        &mut self,
        board: Option<Board>,
        port: Option<Port>,
        ctx: &Context,
    ) {
        let prev_fqbn = self.boards_config.fqbn().map(str::to_owned);
        let prev_port = self.boards_config.port.as_ref().map(|p| p.address.clone());
        let new_fqbn = board.as_ref().map(|b| b.fqbn.clone());
        self.boards_config.board = board;
        self.boards_config.port = port;
        if prev_fqbn != new_fqbn {
            self.boards_config.options.clear();
        }
        if let Some(fqbn) = new_fqbn.clone() {
            self.request_board_details(&fqbn, ctx);
            self.apply_option_defaults(&fqbn);
        }
        let new_port = self.boards_config.port.as_ref().map(|p| p.address.clone());
        self.save_board_settings();
        if prev_port != new_port && (self.serial.monitor_requested || self.serial.plotter_requested)
        {
            self.sync_serial(ctx);
        }
    }

    // ==================================================================
    // Compile / upload / archive
    // ==================================================================

    pub fn build_dir_for(&self, sketch_dir: &Path) -> PathBuf {
        let name = sketch_dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "sketch".to_owned());
        let safe: String = name
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        self.config_dir.join("build").join(safe)
    }

    fn require_sketch_and_board(
        &mut self,
        ctx: &Context,
        need_port: bool,
    ) -> Option<(Sketch, Cli, String, String, BTreeMap<String, String>)> {
        if self.compiling || self.uploading {
            return None;
        }
        let Some(cli) = self.cli.clone() else {
            self.notify_error(
                "Arduino CLI is not available",
                Some(self.cli_missing_message()),
            );
            return None;
        };
        let Some(sketch) = self.sketch.clone() else {
            self.notify_warning(
                "No sketch is open",
                Some("Create or open a sketch first.".to_owned()),
            );
            return None;
        };
        let Some(fqbn) = self.boards_config.fqbn().map(str::to_owned) else {
            self.notify_warning(
                "No board selected",
                Some("Select a board in the toolbar first.".to_owned()),
            );
            self.open_boards_config_dialog(ctx);
            return None;
        };
        let port = if need_port {
            match self.boards_config.port.as_ref().map(|p| p.address.clone()) {
                Some(p) if !p.trim().is_empty() => p,
                _ => {
                    self.notify_warning(
                        "No port selected",
                        Some("Select the port your board is connected to.".to_owned()),
                    );
                    self.open_boards_config_dialog(ctx);
                    return None;
                }
            }
        } else {
            self.boards_config
                .port
                .as_ref()
                .map(|p| p.address.clone())
                .unwrap_or_default()
        };
        let options = self.boards_config.options.clone();
        Some((sketch, cli, fqbn, port, options))
    }

    pub fn start_verify(&mut self, clean: bool, export: bool, ctx: &Context) {
        let Some((sketch, cli, fqbn, port, options)) = self.require_sketch_and_board(ctx, false)
        else {
            return;
        };
        self.flush_buffers_to_disk();
        let build_path = self.build_dir_for(&sketch.dir);
        let opts = CompileOptions {
            sketch_dir: sketch.dir.clone(),
            fqbn: Some(fqbn),
            board_options: options,
            build_path,
            verbose: self.settings.compile_verbose,
            clean,
            export_binaries: export,
            warnings: self.settings.compile_warnings.clone(),
            port: if port.is_empty() { None } else { Some(port) },
            programmer: None,
        };
        let toast_id = self.toast_progress(if export {
            "Exporting compiled binary..."
        } else {
            "Compiling..."
        });
        self.compiling = true;
        self.output.visible = true;
        self.output.tab = BottomTab::Output;
        self.output.text.clear();
        self.output.diagnostics.clear();
        self.output.memory.clear();
        self.output.scroll_to_end = true;
        self.output.busy_label = Some(if export {
            "Compiling and exporting binary...".to_owned()
        } else {
            "Compiling...".to_owned()
        });
        let tx = self.tx.clone();
        let ctx2 = ctx.clone();
        let sketch_dir = sketch.dir.clone();
        thread::spawn(move || {
            let result = cli.compile(&opts).map_err(|e| e.to_string());
            let _ = tx.send(AppEvent::CompileFinished {
                clean,
                export,
                sketch_dir,
                toast_id,
                result,
            });
            ctx2.request_repaint();
        });
    }

    fn finish_compile(
        &mut self,
        _clean: bool,
        export: bool,
        sketch_dir: PathBuf,
        toast_id: u64,
        result: Result<CompileOutcome, String>,
    ) {
        self.compiling = false;
        self.dismiss_toast(toast_id);
        self.output.busy_label = None;
        match result {
            Err(e) => {
                self.output.text = format!("Compilation failed:\n{e}\n");
                self.output.visible = true;
                self.output.tab = BottomTab::Output;
                self.notify_error("Compilation failed", Some(e));
            }
            Ok(outcome) => {
                self.apply_compile_outcome(&outcome, &sketch_dir, export);
                if outcome.success {
                    let detail = memory_summary(&outcome.memory);
                    if export {
                        self.notify_success(
                            "Compiled binary exported",
                            Some(format!("Saved in {}", sketch_dir.display())),
                        );
                    } else {
                        self.notify_success("Done compiling.", detail);
                    }
                } else {
                    let errors = outcome.error_count();
                    let warnings = outcome.warning_count();
                    let detail = format!(
                        "{errors} error{}, {warnings} warning{}",
                        if errors == 1 { "" } else { "s" },
                        if warnings == 1 { "" } else { "s" }
                    );
                    self.notify_error("Compilation failed", Some(detail));
                }
            }
        }
    }

    fn apply_compile_outcome(
        &mut self,
        outcome: &CompileOutcome,
        sketch_dir: &Path,
        _export: bool,
    ) {
        let log = outcome.log_text();
        self.output.text = if outcome.success {
            if log.trim().is_empty() {
                "Done compiling.\n".to_owned()
            } else {
                log
            }
        } else if log.trim().is_empty() {
            outcome
                .error
                .clone()
                .unwrap_or_else(|| "Compilation failed.".to_owned())
        } else {
            log
        };
        self.output.diagnostics = outcome.diagnostics.clone();
        self.output.memory = outcome.memory.clone();
        self.output.visible = true;
        self.output.tab = BottomTab::Output;
        self.output.scroll_to_end = true;
        if outcome.success {
            let build_path = outcome
                .build_path
                .clone()
                .unwrap_or_else(|| self.build_dir_for(sketch_dir));
            if let Some(fqbn) = self.boards_config.fqbn().map(str::to_owned) {
                self.output.last_build = Some(BuildCache {
                    sketch_dir: sketch_dir.to_path_buf(),
                    fqbn,
                    options: self.boards_config.options.clone(),
                    build_path,
                });
            }
        }
        if let Some(diag) = outcome
            .diagnostics
            .iter()
            .find(|d| d.severity == Severity::Error && d.file.is_some() && d.line.is_some())
        {
            self.reveal_diagnostic(diag);
        }
    }

    pub fn reveal_diagnostic(&mut self, diag: &Diagnostic) {
        let Some(file) = diag.file.as_ref() else {
            return;
        };
        let line = diag.line.unwrap_or(1) as usize;
        let col = diag.column.unwrap_or(1) as usize;
        // Only jump to files that exist (ignore generated build artifacts).
        let mut target = sketches::clean_path(file);
        if !target.is_file() {
            return;
        }
        // Map generated sketch copies back to the original .ino when possible.
        if let Some(dir) = &self.sketch {
            let s = target.to_string_lossy().replace('\\', "/");
            let build_marker = "/sketch/";
            if !paths_same(&target, file) && s.contains(build_marker) {
                if let Some(rel) = s.split(build_marker).nth(1) {
                    let candidate = dir.dir.join(rel.trim_end_matches(".cpp"));
                    if candidate.is_file() {
                        target = candidate;
                    }
                }
            }
        }
        if self.open_file_tab(&target) {
            if let Some(f) = self.active_file_mut() {
                f.goto_range = None;
                f.goto_line = Some(line);
                f.goto_col = Some(col);
            }
        }
    }

    pub fn reveal_search_hit(&mut self, hit: &SearchHit) {
        if self.open_file_tab(&hit.path) {
            if let Some(f) = self.active_file_mut() {
                f.goto_range = None;
                f.goto_line = Some(hit.line);
                f.goto_col = Some(hit.column);
            }
        }
    }

    pub fn start_upload(&mut self, using_programmer: bool, ctx: &Context) {
        let Some((sketch, cli, fqbn, port, options)) = self.require_sketch_and_board(ctx, true)
        else {
            return;
        };
        self.flush_buffers_to_disk();
        let auto_verify = self.settings.upload_auto_verify;
        let build_path = self.build_dir_for(&sketch.dir);

        if !auto_verify {
            let cache_matches = self
                .output
                .last_build
                .as_ref()
                .map(|b| b.sketch_dir == sketch.dir && b.fqbn == fqbn && b.build_path.exists())
                .unwrap_or(false);
            if !cache_matches {
                self.notify_error(
                    "No compiled binary found",
                    Some("Verify the sketch first or enable 'Verify code after upload' in Preferences.".to_owned()),
                );
                return;
            }
        }

        let programmer = if using_programmer {
            if self.settings.last_programmer.trim().is_empty() {
                Some("arduinoasisp".to_owned())
            } else {
                Some(self.settings.last_programmer.clone())
            }
        } else {
            None
        };

        let compile_opts = CompileOptions {
            sketch_dir: sketch.dir.clone(),
            fqbn: Some(fqbn.clone()),
            board_options: options.clone(),
            build_path: build_path.clone(),
            verbose: self.settings.compile_verbose,
            clean: false,
            export_binaries: false,
            warnings: self.settings.compile_warnings.clone(),
            port: Some(port.clone()),
            programmer: programmer.clone(),
        };
        let upload_opts = UploadOptions {
            sketch_dir: sketch.dir.clone(),
            fqbn: Some(fqbn),
            board_options: options,
            build_path,
            port: Some(port),
            verbose: self.settings.upload_verbose,
            verify: self.settings.upload_verify,
            programmer,
        };
        let toast_id = self.toast_progress("Uploading...");
        self.uploading = true;
        self.output.visible = true;
        self.output.tab = BottomTab::Output;
        self.output.text.clear();
        self.output.diagnostics.clear();
        self.output.memory.clear();
        self.output.scroll_to_end = true;
        self.output.busy_label = Some("Uploading...".to_owned());
        let tx = self.tx.clone();
        let ctx2 = ctx.clone();
        let sketch_dir = sketch.dir.clone();
        thread::spawn(move || {
            let mut compile = None;
            let result: Result<UploadBundle, String> = (|| {
                let build_dir = if auto_verify {
                    let outcome = cli.compile(&compile_opts).map_err(|e| e.to_string())?;
                    let ok = outcome.success;
                    let bp = outcome
                        .build_path
                        .clone()
                        .unwrap_or_else(|| compile_opts.build_path.clone());
                    compile = Some(outcome);
                    if !ok {
                        return Ok(UploadBundle {
                            compile,
                            upload: UploadOutcome {
                                success: false,
                                stdout: String::new(),
                                stderr: String::new(),
                                error: Some("Compilation failed.".to_owned()),
                            },
                        });
                    }
                    bp
                } else {
                    upload_opts.build_path.clone()
                };
                let mut opts = upload_opts;
                opts.build_path = build_dir;
                let upload = cli.upload(&opts).map_err(|e| e.to_string())?;
                Ok(UploadBundle { compile, upload })
            })();
            // If compile failed via early return above, `compile` was moved into the bundle only on Ok.
            let _ = tx.send(AppEvent::UploadFinished {
                sketch_dir,
                toast_id,
                result,
            });
            ctx2.request_repaint();
        });
    }

    fn finish_upload(
        &mut self,
        sketch_dir: PathBuf,
        toast_id: u64,
        result: Result<UploadBundle, String>,
    ) {
        self.uploading = false;
        self.dismiss_toast(toast_id);
        self.output.busy_label = None;
        match result {
            Err(e) => {
                self.output.text = format!("Upload failed:\n{e}\n");
                self.output.visible = true;
                self.output.tab = BottomTab::Output;
                self.notify_error("Upload failed", Some(e));
            }
            Ok(bundle) => {
                let compile_failed = bundle.compile.as_ref().map(|c| !c.success).unwrap_or(false);
                if let Some(compile) = &bundle.compile {
                    self.apply_compile_outcome(compile, &sketch_dir, false);
                }
                let upload_log = bundle.upload.log_text();
                if compile_failed {
                    let errors = bundle
                        .compile
                        .as_ref()
                        .map(|c| c.error_count())
                        .unwrap_or(1);
                    self.notify_error(
                        "Compilation failed",
                        Some(format!(
                            "{errors} error{}",
                            if errors == 1 { "" } else { "s" }
                        )),
                    );
                    return;
                }
                if bundle.upload.success {
                    self.output.text.push_str(&upload_log);
                    if self.output.text.trim().is_empty() {
                        self.output.text = "Done uploading.\n".to_owned();
                    }
                    self.output.visible = true;
                    self.output.tab = BottomTab::Output;
                    self.output.scroll_to_end = true;
                    self.notify_success("Done uploading.", None);
                } else {
                    self.output.text.push_str(&upload_log);
                    self.output.visible = true;
                    self.output.tab = BottomTab::Output;
                    self.output.scroll_to_end = true;
                    let detail = bundle
                        .upload
                        .error
                        .clone()
                        .unwrap_or_else(|| "Upload failed.".to_owned());
                    self.notify_error("Upload failed", Some(detail));
                }
            }
        }
    }

    pub fn export_binaries(&mut self, ctx: &Context) {
        self.start_verify(false, true, ctx);
    }

    pub fn archive_sketch(&mut self, ctx: &Context) {
        let Some(sketch) = self.sketch.clone() else {
            self.notify_warning("No sketch is open", None);
            return;
        };
        let Some(cli) = self.cli.clone() else {
            self.notify_error(
                "Arduino CLI is not available",
                Some(self.cli_missing_message()),
            );
            return;
        };
        self.flush_buffers_to_disk();
        let default_name = format!("{}.zip", sketch.name);
        let Some(mut archive) = rfd::FileDialog::new()
            .set_title("Archive Sketch")
            .set_directory(sketch.dir.parent().unwrap_or(Path::new(".")))
            .set_file_name(&default_name)
            .add_filter("ZIP archive", &["zip"])
            .save_file()
        else {
            return;
        };
        if archive.extension().is_none() {
            archive.set_extension("zip");
        }
        let toast_id = self.toast_progress("Archiving sketch...");
        let tx = self.tx.clone();
        let ctx2 = ctx.clone();
        let dir = sketch.dir.clone();
        thread::spawn(move || {
            let result = cli
                .archive_sketch(&dir, &archive)
                .map_err(|e| e.to_string());
            let _ = tx.send(AppEvent::ArchiveFinished {
                archive,
                toast_id,
                result,
            });
            ctx2.request_repaint();
        });
    }

    // ==================================================================
    // Sketch file operations
    // ==================================================================

    pub fn show_sketch_folder(&mut self) {
        let Some(sketch) = &self.sketch else {
            self.notify_warning("No sketch is open", None);
            return;
        };
        if let Err(e) = open::that(&sketch.dir) {
            self.notify_error("Could not open the sketch folder", Some(e.to_string()));
        }
    }

    pub fn add_file_dialog(&mut self, ctx: &Context) {
        let Some(sketch) = self.sketch.clone() else {
            self.notify_warning("No sketch is open", None);
            return;
        };
        let Some(source) = rfd::FileDialog::new()
            .set_title("Add File to Sketch")
            .pick_file()
        else {
            return;
        };
        let Some(name) = source.file_name() else {
            return;
        };
        let dest = sketch.dir.join(name);
        if paths_same(&source, &dest) {
            self.notify_info("That file is already in the sketch", None);
            return;
        }
        if dest.exists() {
            self.dialog = Some(Dialog::Confirm {
                title: "Replace File".to_owned(),
                message: format!(
                    "A file named `{}` already exists in this sketch. Do you want to replace it?",
                    name.to_string_lossy()
                ),
                confirm_label: "Replace".to_owned(),
                danger: true,
                action: ConfirmAction::OverwriteAddFile { src: source },
            });
            return;
        }
        self.copy_file_into_sketch(&source, false);
        let _ = ctx;
    }

    pub fn copy_file_into_sketch(&mut self, source: &Path, replace: bool) {
        let Some(sketch) = self.sketch.clone() else {
            return;
        };
        match sketches::add_file_to_sketch(&sketch, source, replace) {
            Ok(dest) => {
                self.open_file_tab(&dest);
                self.notify_success(
                    "File added to sketch",
                    Some(
                        dest.file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default(),
                    ),
                );
                return;
            }
            Err(SketchError::AlreadyExists(_)) => {
                self.dialog = Some(Dialog::Confirm {
                    title: "Replace File".to_owned(),
                    message: format!(
                        "`{}` already exists in this sketch. Replace it?",
                        source
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default()
                    ),
                    confirm_label: "Replace".to_owned(),
                    danger: true,
                    action: ConfirmAction::OverwriteAddFile {
                        src: source.to_path_buf(),
                    },
                });
            }
            Err(e) => {
                self.notify_error("Could not add file", Some(e.to_string()));
            }
        }
    }

    pub fn delete_file(&mut self, path: &Path) {
        if let Err(e) = fs::remove_file(path) {
            self.notify_error("Could not delete file", Some(e.to_string()));
            return;
        }
        // Close any tab editing that file.
        if let Some(idx) = self
            .open_files
            .iter()
            .position(|f| paths_same(&f.path, path))
        {
            self.close_tab(idx);
        }
        self.notify_info(
            "File deleted",
            Some(
                path.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
            ),
        );
    }

    pub fn delete_sketch(&mut self, dir: &Path) {
        if let Some(sketch) = &self.sketch {
            if paths_same(&sketch.dir, dir) {
                self.sketch = None;
                self.open_files.clear();
                self.active_tab = None;
            }
        }
        if let Err(e) = fs::remove_dir_all(dir) {
            self.notify_error("Could not delete sketch", Some(e.to_string()));
            return;
        }
        if self.settings.last_sketch == dir.to_string_lossy() {
            self.settings.last_sketch.clear();
        }
        let s = dir.to_string_lossy().into_owned();
        self.settings.recent_sketches.retain(|p| p != &s);
        self.persist_settings();
        self.refresh_tree();
        self.notify_info(
            "Sketch deleted",
            Some(
                dir.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
            ),
        );
    }

    pub fn rename_file(&mut self, path: &Path, new_name: &str) {
        match sketches::rename_sketch_file(path, new_name) {
            Ok(dest) => {
                for file in &mut self.open_files {
                    if paths_same(&file.path, path) {
                        let was_main = self
                            .sketch
                            .as_ref()
                            .map(|s| paths_same(&s.main_file, path))
                            .unwrap_or(false);
                        file.path = dest.clone();
                        if was_main {
                            // Renaming the main .ino to a different name would break
                            // the sketch; Arduino does not allow it in the tab menu.
                        }
                    }
                }
                self.notify_info(
                    "File renamed",
                    Some(
                        dest.file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default(),
                    ),
                );
            }
            Err(e) => {
                self.notify_error("Could not rename file", Some(e.to_string()));
            }
        }
    }

    pub fn add_zip_library_dialog(&mut self, ctx: &Context) {
        let Some(path) = rfd::FileDialog::new()
            .set_title("Add .ZIP Library")
            .add_filter("ZIP archive", &["zip"])
            .pick_file()
        else {
            return;
        };
        self.install_zip_library(path, ctx);
    }

    pub fn install_zip_library(&mut self, path: PathBuf, ctx: &Context) {
        let zip = path.to_string_lossy().into_owned();
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| zip.clone());
        self.start_task(
            "lib-zip".to_owned(),
            TaskKind::InstallZip,
            name.clone(),
            format!("Installing library from {name}..."),
            ctx,
            Box::new(move |cli| cli.lib_install_zip(Path::new(&zip))),
        );
    }

    // ==================================================================
    // Library / core tasks
    // ==================================================================

    pub fn install_core(&mut self, id_spec: String, base_id: String, name: String, ctx: &Context) {
        let key = busy_key_core(&base_id);
        self.start_task(
            key,
            TaskKind::InstallCore,
            name.clone(),
            format!("Installing {name}..."),
            ctx,
            Box::new(move |cli| cli.core_install(&id_spec)),
        );
    }

    pub fn remove_core(&mut self, id: String, name: String, ctx: &Context) {
        let key = busy_key_core(&id);
        self.start_task(
            key,
            TaskKind::RemoveCore,
            name.clone(),
            format!("Removing {name}..."),
            ctx,
            Box::new(move |cli| cli.core_uninstall(&id)),
        );
    }

    pub fn install_library(&mut self, name: String, version: Option<String>, ctx: &Context) {
        let key = busy_key_lib(&name);
        let display = match &version {
            Some(v) if !v.is_empty() => format!("{name}@{v}"),
            _ => name.clone(),
        };
        self.start_task(
            key,
            TaskKind::InstallLibrary,
            display.clone(),
            format!("Installing {display}..."),
            ctx,
            Box::new(move |cli| cli.lib_install(&name, version.as_deref())),
        );
    }

    pub fn remove_library(&mut self, name: String, ctx: &Context) {
        let key = busy_key_lib(&name);
        self.start_task(
            key,
            TaskKind::RemoveLibrary,
            name.clone(),
            format!("Removing {name}..."),
            ctx,
            Box::new(move |cli| cli.lib_uninstall(&name)),
        );
    }

    pub fn upgrade_library(&mut self, name: String, ctx: &Context) {
        let key = busy_key_lib(&name);
        self.start_task(
            key,
            TaskKind::UpgradeLibrary,
            name.clone(),
            format!("Updating {name}..."),
            ctx,
            Box::new(move |cli| cli.lib_upgrade(&name)),
        );
    }

    pub fn update_indexes(&mut self, ctx: &Context) {
        self.start_task(
            "indexes".to_owned(),
            TaskKind::UpdateIndexes,
            "indexes".to_owned(),
            "Updating indexes...".to_owned(),
            ctx,
            Box::new(|cli| cli.update_indexes()),
        );
    }

    pub fn update_core_index(&mut self, ctx: &Context) {
        self.start_task(
            "core-index".to_owned(),
            TaskKind::UpdateCoreIndex,
            "core index".to_owned(),
            "Updating core index...".to_owned(),
            ctx,
            Box::new(|cli| cli.core_update_index()),
        );
    }

    pub fn update_library_index(&mut self, ctx: &Context) {
        self.start_task(
            "lib-index".to_owned(),
            TaskKind::UpdateLibraryIndex,
            "library index".to_owned(),
            "Updating library index...".to_owned(),
            ctx,
            Box::new(|cli| cli.lib_update_index()),
        );
    }

    pub fn burn_bootloader(&mut self, ctx: &Context) {
        let Some(cli) = self.cli.clone() else {
            self.notify_error(
                "Arduino CLI is not available",
                Some(self.cli_missing_message()),
            );
            return;
        };
        let Some(fqbn) = self.boards_config.fqbn().map(str::to_owned) else {
            self.notify_warning("No board selected", None);
            return;
        };
        let port = self.boards_config.port.as_ref().map(|p| p.address.clone());
        let programmer = if self.settings.last_programmer.trim().is_empty() {
            Some("arduinoasisp".to_owned())
        } else {
            Some(self.settings.last_programmer.clone())
        };
        let target = self
            .boards_config
            .board
            .as_ref()
            .map(|b| b.name.clone())
            .unwrap_or_else(|| fqbn.clone());
        let toast_id = self.toast_progress(format!("Burning bootloader on {target}..."));
        let key = "burn-bootloader".to_owned();
        self.busy.insert(key.clone(), toast_id);
        let tx = self.tx.clone();
        let ctx2 = ctx.clone();
        thread::spawn(move || {
            let result = cli
                .burn_bootloader(&fqbn, port.as_deref(), programmer.as_deref())
                .map_err(|e| e.to_string());
            let _ = tx.send(AppEvent::TaskFinished {
                key,
                toast_id,
                kind: TaskKind::BurnBootloader,
                target,
                result,
            });
            ctx2.request_repaint();
        });
    }

    fn start_task(
        &mut self,
        key: String,
        kind: TaskKind,
        target: String,
        progress: String,
        ctx: &Context,
        task: Box<dyn FnOnce(&Cli) -> Result<TextOutput, cli::CliError> + Send>,
    ) {
        let Some(cli) = self.cli.clone() else {
            self.notify_error(
                "Arduino CLI is not available",
                Some(self.cli_missing_message()),
            );
            return;
        };
        if self.busy.contains_key(&key) {
            return;
        }
        let toast_id = self.toast_progress(progress);
        self.busy.insert(key.clone(), toast_id);
        let tx = self.tx.clone();
        let ctx2 = ctx.clone();
        thread::spawn(move || {
            let result = task(&cli).map_err(|e| e.to_string());
            let _ = tx.send(AppEvent::TaskFinished {
                key,
                toast_id,
                kind,
                target,
                result,
            });
            ctx2.request_repaint();
        });
    }

    fn finish_task(
        &mut self,
        key: String,
        toast_id: u64,
        kind: TaskKind,
        target: String,
        result: Result<TextOutput, String>,
        ctx: &Context,
    ) {
        self.busy.remove(&key);
        self.dismiss_toast(toast_id);
        let (success_title, failure_title) = task_titles(kind, &target);
        match result {
            Ok(out) if out.success => {
                let log = out.log_text();
                let detail = last_nonempty_line(&log);
                if !log.trim().is_empty() {
                    self.output.text = log;
                }
                self.notify_success(success_title, detail);
                self.after_task_refresh(kind, ctx);
            }
            Ok(out) => {
                let log = out.log_text();
                self.output.text = if log.trim().is_empty() {
                    format!("{failure_title}.")
                } else {
                    log.clone()
                };
                self.output.visible = true;
                self.output.tab = BottomTab::Output;
                self.output.scroll_to_end = true;
                self.notify_error(failure_title, last_nonempty_line(&log));
            }
            Err(e) => {
                self.output.text = format!("{e}\n");
                self.output.visible = true;
                self.output.tab = BottomTab::Output;
                self.output.scroll_to_end = true;
                self.notify_error(failure_title, Some(e));
            }
        }
    }

    fn after_task_refresh(&mut self, kind: TaskKind, ctx: &Context) {
        match kind {
            TaskKind::InstallCore
            | TaskKind::RemoveCore
            | TaskKind::UpdateIndexes
            | TaskKind::UpdateCoreIndex => {
                self.refresh_cores(ctx);
                self.refresh_boards(ctx);
                self.refresh_installed_libraries(ctx);
                self.refresh_examples(ctx);
            }
            TaskKind::InstallLibrary
            | TaskKind::RemoveLibrary
            | TaskKind::UpgradeLibrary
            | TaskKind::InstallZip
            | TaskKind::UpdateLibraryIndex => {
                self.refresh_installed_libraries(ctx);
                self.refresh_examples(ctx);
            }
            TaskKind::BurnBootloader => {}
        }
    }

    // ==================================================================
    // Library search
    // ==================================================================

    pub fn trigger_library_search(&mut self, query: String, ctx: &Context) {
        let q = query.trim().to_owned();
        self.libraries.pending_since = None;
        if q.is_empty() {
            self.libraries.search_token += 1;
            self.libraries.loading_search = false;
            self.libraries.results.clear();
            self.libraries.last_search_query.clear();
            return;
        }
        let Some(cli) = self.cli.clone() else {
            self.libraries.results.clear();
            self.libraries.error = Some(self.cli_missing_message());
            return;
        };
        self.libraries.search_token += 1;
        let token = self.libraries.search_token;
        self.libraries.loading_search = true;
        self.libraries.error = None;
        self.libraries.last_search_query = q.clone();
        let tx = self.tx.clone();
        let ctx2 = ctx.clone();
        thread::spawn(move || {
            let result = cli.lib_search(&q).map_err(|e| e.to_string());
            let _ = tx.send(AppEvent::LibrarySearchFinished {
                query: q,
                token,
                result,
            });
            ctx2.request_repaint();
        });
    }

    // ==================================================================
    // Serial Monitor / Plotter
    // ==================================================================

    pub fn toggle_serial_monitor(&mut self, ctx: &Context) {
        if self.serial.monitor_requested {
            self.serial.monitor_requested = false;
            if self.output.tab == BottomTab::SerialMonitor {
                self.output.tab = if self.output.error_count() > 0 {
                    BottomTab::Problems
                } else {
                    BottomTab::Output
                };
            }
        } else {
            self.serial.monitor_requested = true;
            self.output.visible = true;
            self.output.tab = BottomTab::SerialMonitor;
        }
        self.update_bottom_visibility();
        self.sync_serial(ctx);
    }

    pub fn toggle_serial_plotter(&mut self, ctx: &Context) {
        if self.serial.plotter_requested {
            self.serial.plotter_requested = false;
            if self.output.tab == BottomTab::SerialPlotter {
                self.output.tab = if self.serial.monitor_requested {
                    BottomTab::SerialMonitor
                } else if self.output.error_count() > 0 {
                    BottomTab::Problems
                } else {
                    BottomTab::Output
                };
            }
        } else {
            self.serial.plotter_requested = true;
            self.serial.plot_samples.clear();
            self.serial.plot_names.clear();
            self.output.visible = true;
            self.output.tab = BottomTab::SerialPlotter;
        }
        self.update_bottom_visibility();
        self.sync_serial(ctx);
    }

    pub fn close_serial_tab(&mut self, ctx: &Context, plotter: bool) {
        if plotter {
            self.serial.plotter_requested = false;
            if self.output.tab == BottomTab::SerialPlotter {
                self.output.tab = if self.serial.monitor_requested {
                    BottomTab::SerialMonitor
                } else if self.output.error_count() > 0 {
                    BottomTab::Problems
                } else {
                    BottomTab::Output
                };
            }
        } else {
            self.serial.monitor_requested = false;
            if self.output.tab == BottomTab::SerialMonitor {
                self.output.tab = if self.serial.plotter_requested {
                    BottomTab::SerialPlotter
                } else if self.output.error_count() > 0 {
                    BottomTab::Problems
                } else {
                    BottomTab::Output
                };
            }
        }
        self.update_bottom_visibility();
        self.sync_serial(ctx);
    }

    fn update_bottom_visibility(&mut self) {
        if !self.output.visible {
            return;
        }
        // Output panel stays visible while requested; closing the last tab hides it.
        if self.output.tab == BottomTab::Output
            && self.output.text.is_empty()
            && !self.output.visible
        {
            self.output.visible = false;
        }
    }

    pub fn sync_serial(&mut self, ctx: &Context) {
        let want = self.serial.monitor_requested || self.serial.plotter_requested;
        let desired: Option<(String, u32, Option<String>)> = if want {
            self.boards_config.port.as_ref().map(|p| {
                (
                    p.address.clone(),
                    self.settings.serial_baud,
                    self.boards_config.fqbn().map(str::to_owned),
                )
            })
        } else {
            None
        };
        let current = if self.serial.connected {
            self.serial
                .port_address
                .clone()
                .map(|p| (p, self.serial.baud))
        } else {
            None
        };

        if let Some((port, baud, fqbn)) = desired {
            if current.as_ref() == Some(&(port.clone(), baud)) {
                return;
            }
            self.stop_connection();
            self.start_connection(&port, baud, fqbn.as_deref(), ctx);
        } else {
            self.stop_connection();
            if want {
                self.serial.status = "Select a board and port to connect.".to_owned();
            } else {
                self.serial.status = "Not connected.".to_owned();
            }
        }
    }

    fn start_connection(&mut self, port: &str, baud: u32, fqbn: Option<&str>, ctx: &Context) {
        let Some(cli) = self.cli.clone() else {
            self.serial.status = self.cli_missing_message();
            return;
        };
        self.serial.generation += 1;
        let generation = self.serial.generation;
        let mut cmd: Command = cli.monitor_command(port, fqbn, baud);
        match cmd.spawn() {
            Ok(mut child) => {
                let stdin = child.stdin.take();
                let stdout = child.stdout.take();
                let stderr = child.stderr.take();
                self.serial.child = Some(child);
                self.serial.stdin = stdin;
                self.serial.connected = true;
                self.serial.port_address = Some(port.to_owned());
                self.serial.baud = baud;
                self.serial.raw_rx.clear();
                self.serial.status = format!("Connected to {port} at {baud} baud");
                let tx = self.tx.clone();
                let ctx2 = ctx.clone();
                if let Some(stdout) = stdout {
                    thread::spawn(move || {
                        use std::io::Read;
                        let mut reader = stdout;
                        let mut buf = [0u8; 1024];
                        loop {
                            match reader.read(&mut buf) {
                                Ok(0) => break,
                                Ok(n) => {
                                    let text = String::from_utf8_lossy(&buf[..n]).into_owned();
                                    if tx.send(AppEvent::SerialData { generation, text }).is_err() {
                                        break;
                                    }
                                    ctx2.request_repaint();
                                }
                                Err(_) => break,
                            }
                        }
                        let _ = tx.send(AppEvent::SerialStopped { generation });
                        ctx2.request_repaint();
                    });
                }
                if let Some(stderr) = stderr {
                    let tx = self.tx.clone();
                    let ctx2 = ctx.clone();
                    thread::spawn(move || {
                        use std::io::{BufRead, BufReader};
                        let reader = BufReader::new(stderr);
                        for line in reader.lines().map_while(Result::ok) {
                            let trimmed = line.trim().to_owned();
                            if trimmed.is_empty() {
                                continue;
                            }
                            let _ = tx.send(AppEvent::SerialError {
                                generation,
                                text: trimmed,
                            });
                            ctx2.request_repaint();
                        }
                    });
                }
            }
            Err(e) => {
                self.serial.connected = false;
                self.serial.status = format!("Could not open {port}: {e}");
                self.notify_error("Serial connection failed", Some(e.to_string()));
            }
        }
    }

    pub fn stop_connection(&mut self) {
        if let Some(mut child) = self.serial.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.serial.stdin = None;
        self.serial.connected = false;
        self.serial.port_address = None;
        self.serial.generation += 1;
    }

    pub fn ingest_serial_data(&mut self, text: &str) {
        self.serial.raw_rx.push_str(text);
        if self.serial.raw_rx.len() > 2_000_000 {
            // Guard against a board streaming without newlines.
            let keep_from = self.serial.raw_rx.len().saturating_sub(100_000);
            let cut = floor_boundary(&self.serial.raw_rx, keep_from);
            self.serial.raw_rx.drain(0..cut);
        }
        while let Some(pos) = self.serial.raw_rx.find('\n') {
            let mut line: String = self.serial.raw_rx.drain(..=pos).collect();
            while line.ends_with('\n') || line.ends_with('\r') {
                line.pop();
            }
            self.push_serial_line(&line);
        }
        // Also flush complete-looking chunks ending in '\r' (some sketches use CR only).
        if self.serial.raw_rx.contains('\r')
            && !self.serial.raw_rx.contains('\n')
            && self.serial.raw_rx.len() < 4096
        {
            let mut line = std::mem::take(&mut self.serial.raw_rx);
            while line.ends_with('\r') {
                line.pop();
            }
            if !line.is_empty() {
                self.push_serial_line(&line);
            }
        }
    }

    fn push_serial_line(&mut self, line: &str) {
        let display = if self.serial.timestamp {
            format!("[{}] {}", chrono::Local::now().format("%H:%M:%S%.3f"), line)
        } else {
            line.to_owned()
        };
        self.serial.lines.push(display);
        if self.serial.lines.len() > 5000 {
            let drop = self.serial.lines.len() - 5000;
            self.serial.lines.drain(0..drop);
        }
        let (values, labels) = parse_plot_line(line);
        if values.is_empty() {
            return;
        }
        let count = values.len();
        if self.serial.plot_samples.is_empty() || self.serial.plot_names.len() != count {
            self.serial.plot_samples.clear();
            self.serial.plot_names = vec![String::new(); count];
            for i in 0..count {
                self.serial.plot_names[i] = format!("Channel {}", i + 1);
            }
        }
        for (i, label) in labels.into_iter().enumerate() {
            if let Some(l) = label {
                if i < self.serial.plot_names.len() {
                    self.serial.plot_names[i] = l;
                }
            }
        }
        if !self.serial.plot_paused {
            self.serial.plot_samples.push(values);
            let max = self.settings.plotter_samples.max(20);
            if self.serial.plot_samples.len() > max {
                let drop = self.serial.plot_samples.len() - max;
                self.serial.plot_samples.drain(0..drop);
            }
        }
    }

    pub fn send_serial(&mut self, ctx: &Context) {
        let Some(stdin) = self.serial.stdin.as_mut() else {
            self.notify_warning("Serial port is not connected", None);
            return;
        };
        let ending = match self.settings.serial_line_ending.as_str() {
            "No Line Ending" => "",
            "Carriage Return" => "\r",
            "Both NL & CR" => "\r\n",
            _ => "\n",
        };
        let mut data = self.serial.input.clone();
        // Sending an empty line with an ending is a common way to poll the board.
        let payload = format!("{data}{ending}");
        data.clear();
        match stdin
            .write_all(payload.as_bytes())
            .and_then(|_| stdin.flush())
        {
            Ok(()) => {
                self.serial.input.clear();
                self.serial.focus_input = true;
                let _ = ctx;
            }
            Err(e) => {
                self.notify_error("Failed to send serial data", Some(e.to_string()));
            }
        }
    }

    // ==================================================================
    // Workspace search
    // ==================================================================

    pub fn run_workspace_search(&mut self) {
        let query = self.search.query.clone();
        let case_sensitive = self.search.case_sensitive;
        self.search.results.clear();
        self.search.truncated = false;
        self.search.searched_query = query.clone();
        if query.trim().is_empty() {
            return;
        }
        let Some(sketch) = self.sketch.clone() else {
            return;
        };
        let files = sketches::list_sketch_files(&sketch, false);
        'files: for path in files {
            let Ok(bytes) = fs::read(&path) else {
                continue;
            };
            if bytes.len() as u64 > OPEN_FILE_LIMIT || bytes.contains(&0) {
                continue;
            }
            let text = String::from_utf8_lossy(&bytes);
            for (line_idx, line) in text.lines().enumerate() {
                let matches = crate::app::editor::find_matches(line, &query, case_sensitive, false);
                for (start, _end) in matches {
                    let column = line[..start].chars().count() + 1;
                    let preview = line.trim().chars().take(160).collect::<String>();
                    self.search.results.push(SearchHit {
                        path: path.clone(),
                        line: line_idx + 1,
                        column,
                        preview,
                        line_text: line.to_owned(),
                    });
                    if self.search.results.len() >= 300 {
                        self.search.truncated = true;
                        break 'files;
                    }
                }
            }
        }
    }

    // ==================================================================
    // Shortcuts
    // ==================================================================

    fn handle_shortcuts(&mut self, ctx: &Context) {
        // Do not fire editor shortcuts while a dialog is open; modal handles Enter/Esc.
        if self.dialog.is_some() {
            return;
        }
        let cmd = Modifiers::COMMAND;
        let shift = Modifiers::COMMAND.plus(Modifiers::SHIFT);
        let alt = Modifiers::COMMAND.plus(Modifiers::ALT);
        let shortcut = |mods: Modifiers, key: Key| KeyboardShortcut::new(mods, key);

        let pressed = |ctx: &Context, mods: Modifiers, key: Key| -> bool {
            ctx.input_mut(|i| i.consume_shortcut(&shortcut(mods, key)))
        };

        let events: Vec<ShortcutAction> = {
            let mut v = Vec::new();
            if pressed(ctx, cmd, Key::N) {
                v.push(ShortcutAction::New);
            }
            if pressed(ctx, cmd, Key::O) {
                v.push(ShortcutAction::Open);
            }
            if pressed(ctx, shift, Key::S) {
                v.push(ShortcutAction::SaveAs);
            } else if pressed(ctx, cmd, Key::S) {
                v.push(ShortcutAction::Save);
            }
            if pressed(ctx, shift, Key::R) {
                v.push(ShortcutAction::VerifyClean);
            } else if pressed(ctx, cmd, Key::R) {
                v.push(ShortcutAction::Verify);
            }
            if pressed(ctx, alt, Key::S) {
                v.push(ShortcutAction::ExportBinaries);
            }
            if pressed(ctx, shift, Key::U) {
                v.push(ShortcutAction::UploadProgrammer);
            } else if pressed(ctx, cmd, Key::U) {
                v.push(ShortcutAction::Upload);
            }
            if pressed(ctx, cmd, Key::F) {
                v.push(ShortcutAction::OpenFind);
            }
            if pressed(ctx, shift, Key::F) {
                v.push(ShortcutAction::WorkspaceSearch);
            }
            if pressed(ctx, cmd, Key::G) {
                v.push(ShortcutAction::FindNext);
            }
            if pressed(ctx, shift, Key::G) {
                v.push(ShortcutAction::FindPrevious);
            }
            if pressed(ctx, cmd, Key::Slash) {
                v.push(ShortcutAction::ToggleComment);
            }
            if pressed(ctx, cmd, Key::T) {
                v.push(ShortcutAction::AutoFormat);
            }
            if pressed(ctx, cmd, Key::Comma) {
                v.push(ShortcutAction::Preferences);
            }
            if pressed(ctx, shift, Key::M) {
                v.push(ShortcutAction::SerialMonitor);
            }
            if pressed(ctx, shift, Key::L) {
                v.push(ShortcutAction::SerialPlotter);
            }
            if pressed(ctx, shift, Key::I) {
                v.push(ShortcutAction::Libraries);
            }
            if pressed(ctx, shift, Key::B) {
                v.push(ShortcutAction::Boards);
            }
            if pressed(ctx, cmd, Key::W) {
                v.push(ShortcutAction::CloseTab);
            }
            if pressed(ctx, cmd, Key::Q) {
                v.push(ShortcutAction::Quit);
            }
            if pressed(ctx, Modifiers::NONE, Key::F3) {
                v.push(ShortcutAction::FindNext);
            }
            if pressed(ctx, Modifiers::SHIFT, Key::F3) {
                v.push(ShortcutAction::FindPrevious);
            }
            if pressed(ctx, Modifiers::NONE, Key::Escape) && self.find.open {
                v.push(ShortcutAction::CloseFind);
            }
            v
        };

        for action in events {
            match action {
                ShortcutAction::New => self.request_action(PendingAction::NewSketch, ctx),
                ShortcutAction::Open => self.open_sketch_dialog(ctx),
                ShortcutAction::Save => {
                    let _ = self.save_active(ctx);
                }
                ShortcutAction::SaveAs => {
                    let _ = self.save_as(ctx);
                }
                ShortcutAction::Verify => self.start_verify(false, false, ctx),
                ShortcutAction::VerifyClean => self.start_verify(true, false, ctx),
                ShortcutAction::ExportBinaries => self.export_binaries(ctx),
                ShortcutAction::Upload => self.start_upload(false, ctx),
                ShortcutAction::UploadProgrammer => self.start_upload(true, ctx),
                ShortcutAction::OpenFind => self.open_find(false, ctx),
                ShortcutAction::WorkspaceSearch => {
                    self.sidebar_open = true;
                    self.sidebar_view = SidebarView::Search;
                }
                ShortcutAction::FindNext => self.find_step(true, ctx),
                ShortcutAction::FindPrevious => self.find_step(false, ctx),
                ShortcutAction::ToggleComment => self.toggle_comment_active(ctx),
                ShortcutAction::AutoFormat => self.auto_format_active(ctx),
                ShortcutAction::Preferences => self.open_preferences_dialog(),
                ShortcutAction::SerialMonitor => self.toggle_serial_monitor(ctx),
                ShortcutAction::SerialPlotter => self.toggle_serial_plotter(ctx),
                ShortcutAction::Libraries => self.show_sidebar_view(SidebarView::Libraries, ctx),
                ShortcutAction::Boards => self.show_sidebar_view(SidebarView::Boards, ctx),
                ShortcutAction::CloseTab => self.close_active_tab(ctx),
                ShortcutAction::Quit => self.request_action(PendingAction::Quit, ctx),
                ShortcutAction::CloseFind => self.close_find(),
            }
        }
    }

    // ==================================================================
    // Commands used by menus, toolbar and dialogs
    // ==================================================================

    pub fn open_sketch_dialog(&mut self, ctx: &Context) {
        let start_dir = self.settings.sketchbook_path();
        let picked = rfd::FileDialog::new()
            .set_title("Open Sketch")
            .set_directory(&start_dir)
            .add_filter("Arduino sketch", &["ino", "pde"])
            .pick_file();
        let Some(path) = picked else {
            return;
        };
        let dir = path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| path.clone());
        self.request_action(PendingAction::OpenSketch(dir), ctx);
    }

    pub fn show_sidebar_view(&mut self, view: SidebarView, ctx: &Context) {
        if self.sidebar_open && self.sidebar_view == view {
            self.sidebar_open = false;
            self.settings.show_sidebar = false;
            self.persist_settings();
            return;
        }
        self.sidebar_open = true;
        self.sidebar_view = view;
        self.settings.show_sidebar = true;
        self.persist_settings();
        if view == SidebarView::Boards {
            self.ensure_cores_loaded(ctx);
        } else if view == SidebarView::Libraries {
            if !self.libraries.loaded && !self.libraries.loading_installed {
                self.refresh_installed_libraries(ctx);
            }
        } else if view == SidebarView::Sketchbook {
            self.refresh_tree();
        } else if view == SidebarView::Search {
            if self.search.searched_query != self.search.query {
                self.run_workspace_search();
            }
        }
        if !self
            .cli_dump
            .as_ref()
            .map(|d| d.data_dir.is_dir())
            .unwrap_or(false)
        {
            self.refresh_boards(ctx);
        }
    }

    pub fn open_preferences_dialog(&mut self) {
        let draft = self.settings.clone();
        let urls_text = draft.additional_urls.join("\n");
        self.dialog = Some(Dialog::Preferences {
            draft,
            urls_text,
            error: None,
        });
    }

    pub fn open_about_dialog(&mut self) {
        self.dialog = Some(Dialog::About);
    }

    /// Applies changed preferences after the Preferences dialog is accepted.
    pub fn apply_preferences(&mut self, ctx: &Context, new_settings: Settings) {
        let old = self.settings.clone();
        let mut merged = new_settings;
        // Non-preference runtime fields are owned by the app.
        merged.recent_sketches = old.recent_sketches.clone();
        merged.last_sketch = old.last_sketch.clone();
        merged.last_fqbn = old.last_fqbn.clone();
        merged.last_port = old.last_port.clone();
        merged.last_board_name = old.last_board_name.clone();
        merged.last_board_options = old.last_board_options.clone();
        merged.last_programmer = old.last_programmer.clone();
        merged.window_width = old.window_width;
        merged.window_height = old.window_height;
        merged.cli_config_file = old.cli_config_file.clone();
        merged.sidebar_width = old.sidebar_width;
        merged.bottom_panel_height = old.bottom_panel_height;
        merged.show_sidebar = old.show_sidebar;
        merged.sketchbook_dir = if merged.sketchbook_dir.trim().is_empty() {
            settings::default_sketchbook_dir()
                .to_string_lossy()
                .into_owned()
        } else {
            merged.sketchbook_dir.trim().to_owned()
        };
        self.settings = merged;
        self.serial.auto_scroll = self.settings.serial_autoscroll;
        self.serial.timestamp = self.settings.serial_timestamp;
        self.serial.baud = self.settings.serial_baud;
        self.apply_theme_now(ctx);

        let cli_changed = old.cli_path != self.settings.cli_path;
        let config_changed = old.additional_urls != self.settings.additional_urls
            || old.sketchbook_dir != self.settings.sketchbook_dir;
        let sketchbook_changed = old.sketchbook_dir != self.settings.sketchbook_dir;

        if cli_changed {
            self.detect_cli();
            self.cores.loaded = false;
            self.libraries.loaded = false;
        }
        if config_changed && !self.external_cli_config {
            if let Err(e) = cli::write_cli_config_dirs(
                &self.cli_config_file,
                self.settings.cli_data_path().as_deref(),
                Some(&self.settings.sketchbook_path()),
                self.settings.cli_builtin_libraries_path().as_deref(),
                &self.settings.additional_urls,
            ) {
                self.notify_error("Could not update arduino-cli.yaml", Some(e.to_string()));
            }
            self.cli = self
                .cli
                .clone()
                .map(|c| Cli::new(c.path()).with_config_file(Some(self.cli_config_file.clone())));
        }
        if sketchbook_changed {
            self.refresh_tree();
            self.refresh_installed_libraries(ctx);
            self.refresh_examples(ctx);
        }
        self.boards_loading = false;
        self.refresh_boards(ctx);
        if self.sidebar_open && self.sidebar_view == SidebarView::Boards {
            self.refresh_cores(ctx);
        }
        if self.settings.serial_baud != old.serial_baud
            && (self.serial.monitor_requested || self.serial.plotter_requested)
        {
            self.sync_serial(ctx);
        }
        self.persist_settings();
        self.update_title(ctx);
    }

    pub fn open_find(&mut self, replace: bool, ctx: &Context) {
        self.find.open = true;
        if replace {
            self.find.show_replace = true;
        }
        self.find.focus_query = true;
        if let Some(file) = self.active_file() {
            if self.find.query.is_empty() {
                // Seed the query from the current selection if available.
                let id = editor::editor_id(&file.path);
                if let Some(state) = egui::text_edit::TextEditState::load(ctx, id) {
                    if let Some(range) = state.cursor.char_range() {
                        let sorted = range.sorted_cursors();
                        let content = &file.content;
                        let s = editor::char_to_byte(content, sorted[0].index.0);
                        let e = editor::char_to_byte(content, sorted[1].index.0);
                        if e > s && e - s <= 200 {
                            let selected = &content[s..e];
                            if !selected.contains('\n') {
                                self.find.query = selected.to_owned();
                            }
                        }
                    }
                }
            }
        }
        self.find.active_index = None;
    }

    pub fn close_find(&mut self) {
        self.find.open = false;
        self.find.focus_query = false;
        self.find.active_index = None;
    }

    pub fn active_find_matches(&self) -> Vec<(usize, usize)> {
        let Some(file) = self.active_file() else {
            return Vec::new();
        };
        if !self.find.open || self.find.query.is_empty() {
            return Vec::new();
        }
        editor::find_matches(
            &file.content,
            &self.find.query,
            self.find.match_case,
            self.find.whole_word,
        )
    }

    pub fn find_step(&mut self, forward: bool, ctx: &Context) {
        let Some(file_idx) = self.active_tab else {
            return;
        };
        let content = self.open_files[file_idx].content.clone();
        let matches = editor::find_matches(
            &content,
            &self.find.query,
            self.find.match_case,
            self.find.whole_word,
        );
        if matches.is_empty() {
            return;
        }
        // Determine current caret char index.
        let id = editor::editor_id(&self.open_files[file_idx].path);
        let caret_char = egui::text_edit::TextEditState::load(ctx, id)
            .and_then(|s| s.cursor.char_range())
            .map(|r| r.primary.index.0)
            .unwrap_or(0);
        let caret_byte = editor::char_to_byte(&content, caret_char);
        let next_index = if forward {
            matches
                .iter()
                .position(|(s, _)| *s > caret_byte)
                .unwrap_or(0)
        } else {
            matches
                .iter()
                .rposition(|(_, e)| *e < caret_byte)
                .unwrap_or(matches.len() - 1)
        };
        let (s, e) = matches[next_index];
        self.find.active_index = Some(next_index);
        let path = self.open_files[file_idx].path.clone();
        let line = editor::char_line_col(&content, editor::byte_to_char(&content, s)).0;
        if let Some(f) = self.open_files.get_mut(file_idx) {
            f.cursor_line = line;
            // Delegate scrolling and selecting the match to the editor widget.
            f.goto_line = None;
            f.goto_col = None;
            f.goto_range = Some((s, e));
        }
        let _ = path;
    }

    pub fn apply_find_result_flags(&mut self, _ctx: &Context) {}

    pub fn replace_current(&mut self, ctx: &Context) {
        let query = self.find.query.clone();
        let match_case = self.find.match_case;
        let whole_word = self.find.whole_word;
        let replacement = self.find.replace.clone();
        let Some(file) = self.active_file_mut() else {
            return;
        };
        let content = file.content.clone();
        let id = editor::editor_id(&file.path);
        let state = egui::text_edit::TextEditState::load(ctx, id);
        let Some(range) = state.and_then(|s| s.cursor.char_range()) else {
            return;
        };
        let sorted = range.sorted_cursors();
        let s = editor::char_to_byte(&content, sorted[0].index.0);
        let e = editor::char_to_byte(&content, sorted[1].index.0);
        if s >= e || e > content.len() {
            return;
        }
        let selected_matches = editor::find_matches(&content[s..e], &query, match_case, whole_word);
        if selected_matches.len() != 1
            || selected_matches[0].0 != 0
            || selected_matches[0].1 != e - s
        {
            return;
        }
        let mut new_content = String::with_capacity(content.len() - (e - s) + replacement.len());
        new_content.push_str(&content[..s]);
        new_content.push_str(&replacement);
        new_content.push_str(&content[e..]);
        let caret = s + replacement.len();
        editor::apply_programmatic_edit(ctx, file, new_content, Some((caret, caret)));
        self.find.active_index = None;
        self.find_step(true, ctx);
    }

    pub fn replace_all_find(&mut self, ctx: &Context) {
        let query = self.find.query.clone();
        let replace = self.find.replace.clone();
        let match_case = self.find.match_case;
        let whole_word = self.find.whole_word;
        let Some(file) = self.active_file_mut() else {
            return;
        };
        let count = editor::replace_all(ctx, file, &query, &replace, match_case, whole_word);
        if count > 0 {
            let msg = format!(
                "Replaced {count} occurrence{}",
                if count == 1 { "" } else { "s" }
            );
            self.notify_info(msg, None);
        }
        self.find.active_index = None;
    }

    pub fn toggle_comment_active(&mut self, ctx: &Context) {
        let Some(i) = self.active_tab else {
            return;
        };
        let file = &mut self.open_files[i];
        if syntax::language_for(&file.path) != syntax::Language::Cpp {
            self.notify_info("Comment toggling is only available for C/C++ files", None);
            return;
        }
        editor::toggle_line_comment(ctx, file);
    }

    pub fn auto_format_active(&mut self, ctx: &Context) {
        let Some(i) = self.active_tab else {
            return;
        };
        let file = &mut self.open_files[i];
        if editor::auto_format(ctx, file) {
            self.notify_info("Auto Format applied", None);
        } else {
            self.notify_info("Auto Format is only available for C/C++ files", None);
        }
    }

    pub fn include_library(&mut self, library: &Library, ctx: &Context) {
        let Some(i) = self.active_tab else {
            self.notify_warning("Open a sketch file first", None);
            return;
        };
        let header = library.include_header();
        let file = &mut self.open_files[i];
        if syntax::language_for(&file.path) != syntax::Language::Cpp {
            self.notify_warning("Include Library works in C/C++ files", None);
            return;
        }
        let insertion = format!("#include <{header}>\n");
        editor::insert_at_cursor(ctx, file, &insertion);
        self.notify_info(format!("Included {header}"), None);
    }

    pub fn zoom_editor(&mut self, delta: f32, ctx: &Context) {
        let new_size = (self.settings.editor_font_size + delta).clamp(9.0, 36.0);
        if (new_size - self.settings.editor_font_size).abs() > f32::EPSILON {
            self.settings.editor_font_size = new_size;
            self.apply_theme_now(ctx);
            self.persist_settings();
        }
    }

    // ==================================================================
    // Edit commands (menu bar / shortcuts)
    // ==================================================================

    pub fn undo_active(&mut self, ctx: &Context) {
        let changed = match self.active_file_mut() {
            Some(file) => editor::undo_editor(ctx, file),
            None => false,
        };
        if changed {
            self.update_title(ctx);
        }
    }

    pub fn redo_active(&mut self, ctx: &Context) {
        let changed = match self.active_file_mut() {
            Some(file) => editor::redo_editor(ctx, file),
            None => false,
        };
        if changed {
            self.update_title(ctx);
        }
    }

    fn active_selection_bytes(&self, ctx: &Context) -> Option<(usize, usize)> {
        let file = self.active_file()?;
        let state = egui::text_edit::TextEditState::load(ctx, editor::editor_id(&file.path))?;
        let range = state.cursor.char_range()?;
        let sorted = range.sorted_cursors();
        let s = editor::char_to_byte(&file.content, sorted[0].index.0);
        let e = editor::char_to_byte(&file.content, sorted[1].index.0);
        if e > s {
            Some((s, e))
        } else {
            None
        }
    }

    pub fn copy_active(&mut self, ctx: &Context) {
        let Some((s, e)) = self.active_selection_bytes(ctx) else {
            return;
        };
        if let Some(file) = self.active_file() {
            ctx.copy_text(file.content[s..e].to_owned());
        }
    }

    pub fn cut_active(&mut self, ctx: &Context) {
        let Some((s, e)) = self.active_selection_bytes(ctx) else {
            return;
        };
        let text = match self.active_file() {
            Some(file) => file.content[s..e].to_owned(),
            None => return,
        };
        ctx.copy_text(text);
        if let Some(file) = self.active_file_mut() {
            editor::replace_selection(ctx, file, "");
        }
        self.update_title(ctx);
    }

    pub fn paste_active(&mut self, ctx: &Context) {
        let text = match arboard::Clipboard::new().and_then(|mut c| c.get_text()) {
            Ok(t) => t,
            Err(_) => {
                self.notify_warning("Clipboard is empty or unavailable", None);
                return;
            }
        };
        let pasted = match self.active_file_mut() {
            Some(file) => editor::replace_selection(ctx, file, &text),
            None => false,
        };
        if !pasted {
            self.notify_warning("Click in the editor before pasting", None);
        }
        self.update_title(ctx);
    }

    pub fn copy_forum_active(&mut self, ctx: &Context) {
        let Some(file) = self.active_file() else {
            return;
        };
        let text = match self.active_selection_bytes(ctx) {
            Some((s, e)) => file.content[s..e].to_owned(),
            None => file.content.clone(),
        };
        let lang = match syntax::language_for(&file.path) {
            syntax::Language::Cpp => "cpp",
            syntax::Language::Json => "json",
            _ => "text",
        };
        let formatted = format!("```{lang}\n{}\n```", text.trim_end_matches('\n'));
        ctx.copy_text(formatted);
        self.notify_info("Copied for forum", None);
    }

    pub fn select_all_active(&mut self, ctx: &Context) {
        let Some(file) = self.active_file() else {
            return;
        };
        let id = editor::editor_id(&file.path);
        let mut state = egui::text_edit::TextEditState::load(ctx, id).unwrap_or_default();
        let count = file.content.chars().count();
        state
            .cursor
            .set_char_range(Some(egui::text_selection::CCursorRange::two(
                egui::text::CCursor::new(0),
                egui::text::CCursor::new(count),
            )));
        state.store(ctx, id);
        ctx.memory_mut(|m| m.request_focus(id));
    }

    pub fn indent_active(&mut self, increase: bool, ctx: &Context) {
        let Some(idx) = self.active_tab else {
            return;
        };
        let file = &mut self.open_files[idx];
        let id = editor::editor_id(&file.path);
        let content = file.content.clone();
        let state = egui::text_edit::TextEditState::load(ctx, id);
        let (start_char, end_char) = state
            .and_then(|s| s.cursor.char_range())
            .map(|r| {
                let sorted = r.sorted_cursors();
                (sorted[0].index.0, sorted[1].index.0)
            })
            .unwrap_or((0, 0));
        let start_byte = editor::char_to_byte(&content, start_char);
        let end_byte = editor::char_to_byte(&content, end_char);
        let first = content[..start_byte]
            .rfind('\n')
            .map(|i| i + 1)
            .unwrap_or(0);
        let effective_end = if end_byte > start_byte
            && end_byte > 0
            && content.as_bytes().get(end_byte - 1) == Some(&b'\n')
        {
            end_byte - 1
        } else {
            end_byte
        };
        let last = content[effective_end..]
            .find('\n')
            .map(|i| effective_end + i)
            .unwrap_or(content.len());
        let mut ranges: Vec<(usize, usize)> = Vec::new();
        let mut pos = first;
        loop {
            let line_end = content[pos..]
                .find('\n')
                .map(|i| pos + i)
                .unwrap_or(content.len());
            let vis_end = if content[pos..line_end].ends_with('\r') {
                line_end - 1
            } else {
                line_end
            };
            ranges.push((pos, vis_end));
            if line_end >= content.len() || line_end >= last {
                break;
            }
            pos = line_end + 1;
        }
        let mut new_content = content.clone();
        for (s, e) in ranges.iter().rev() {
            let line = &content[*s..*e];
            if increase {
                if !line.trim().is_empty() {
                    new_content.insert_str(*s, "  ");
                }
            } else {
                let remove = if line.starts_with('\t') {
                    1
                } else {
                    line.chars().take_while(|c| *c == ' ').count().min(2)
                };
                if remove > 0 {
                    new_content.replace_range(*s..*s + remove, "");
                }
            }
        }
        if new_content != content {
            let caret = new_content.len().min(content.len());
            editor::apply_programmatic_edit(ctx, file, new_content, Some((caret, caret)));
        }
        self.update_title(ctx);
    }
}

// ======================================================================
// Free helpers
// ======================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ShortcutAction {
    New,
    Open,
    Save,
    SaveAs,
    Verify,
    VerifyClean,
    ExportBinaries,
    Upload,
    UploadProgrammer,
    OpenFind,
    WorkspaceSearch,
    FindNext,
    FindPrevious,
    ToggleComment,
    AutoFormat,
    Preferences,
    SerialMonitor,
    SerialPlotter,
    Libraries,
    Boards,
    CloseTab,
    Quit,
    CloseFind,
}

fn save_screenshot(path: &Path, image: &egui::ColorImage) -> bool {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let pixels = image.pixels();
    let mut rgba = Vec::with_capacity(pixels.len() * 4);
    for p in pixels {
        rgba.extend_from_slice(&p.to_array());
    }
    let result = image::save_buffer(
        path,
        &rgba,
        image.width() as u32,
        image.height() as u32,
        image::ColorType::Rgba8,
    );
    match result {
        Ok(()) => true,
        Err(e) => {
            eprintln!("failed to save screenshot {}: {e}", path.display());
            false
        }
    }
}

pub fn system_is_dark(ctx: &Context) -> bool {
    ctx.system_theme()
        .map(|t| t == egui::Theme::Dark)
        .unwrap_or(true)
}

pub(crate) fn apply_details_to_draft(draft: &mut BoardsConfig, details: &BoardDetails) {
    let mut options = BTreeMap::new();
    for opt in &details.options {
        let current = draft.options.get(&opt.option);
        let valid = current.filter(|v| opt.values.iter().any(|x| &x.value == *v));
        let chosen = valid
            .cloned()
            .or_else(|| {
                opt.values
                    .iter()
                    .find(|v| v.selected)
                    .map(|v| v.value.clone())
            })
            .or_else(|| opt.values.first().map(|v| v.value.clone()));
        if let Some(value) = chosen {
            options.insert(opt.option.clone(), value);
        }
    }
    draft.options = options;
}

pub fn paths_same(a: &Path, b: &Path) -> bool {
    settings::paths_equal(a, b)
}

fn floor_boundary(text: &str, mut byte: usize) -> usize {
    byte = byte.min(text.len());
    while byte > 0 && !text.is_char_boundary(byte) {
        byte -= 1;
    }
    byte
}

pub fn task_titles(kind: TaskKind, target: &str) -> (String, String) {
    match kind {
        TaskKind::InstallCore => (
            format!("{target} installed"),
            format!("Failed to install {target}"),
        ),
        TaskKind::RemoveCore => (
            format!("{target} removed"),
            format!("Failed to remove {target}"),
        ),
        TaskKind::InstallLibrary => (
            format!("{target} installed"),
            format!("Failed to install {target}"),
        ),
        TaskKind::RemoveLibrary => (
            format!("{target} removed"),
            format!("Failed to remove {target}"),
        ),
        TaskKind::UpgradeLibrary => (
            format!("{target} updated"),
            format!("Failed to update {target}"),
        ),
        TaskKind::InstallZip => (
            "Library installed".to_owned(),
            "Failed to install library from ZIP".to_owned(),
        ),
        TaskKind::UpdateIndexes => (
            "Indexes updated".to_owned(),
            "Failed to update indexes".to_owned(),
        ),
        TaskKind::UpdateCoreIndex => (
            "Core index updated".to_owned(),
            "Failed to update core index".to_owned(),
        ),
        TaskKind::UpdateLibraryIndex => (
            "Library index updated".to_owned(),
            "Failed to update library index".to_owned(),
        ),
        TaskKind::BurnBootloader => (
            "Bootloader burned".to_owned(),
            "Failed to burn bootloader".to_owned(),
        ),
    }
}

fn last_nonempty_line(text: &str) -> Option<String> {
    text.lines()
        .rev()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(|l| l.chars().take(180).collect())
}

fn last_line_or(text: &str, fallback: &str) -> String {
    last_nonempty_line(text).unwrap_or_else(|| fallback.to_owned())
}

fn memory_summary(memory: &[MemoryUsage]) -> Option<String> {
    let mut parts = Vec::new();
    for m in memory {
        let label = match m.name.as_str() {
            "text" => "flash",
            "data" => "RAM",
            other => other,
        };
        parts.push(format!("{label}: {} bytes ({:.0}%)", m.size, m.percent()));
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(", "))
    }
}

/// Parses one serial line for the plotter.
///
/// Accepts whitespace/comma/semicolon separated numbers and optional
/// `label:value` tokens, e.g. `temp:23.5, hum:61` or `1 2 3`.
pub fn parse_plot_line(line: &str) -> (Vec<f64>, Vec<Option<String>>) {
    let mut values = Vec::new();
    let mut labels: Vec<Option<String>> = Vec::new();
    for raw in line.split(|c: char| c.is_whitespace() || c == ',' || c == ';') {
        let token = raw.trim();
        if token.is_empty() {
            continue;
        }
        if let Some((label, num)) = token.rsplit_once(':') {
            if let Ok(v) = num.trim().parse::<f64>() {
                if v.is_finite() {
                    values.push(v);
                    labels.push(Some(label.trim().to_owned()));
                    continue;
                }
            }
        }
        // Tokens like "temp=23.5"
        if let Some((label, num)) = token.rsplit_once('=') {
            if let Ok(v) = num.trim().parse::<f64>() {
                if v.is_finite() {
                    values.push(v);
                    labels.push(Some(label.trim().to_owned()));
                    continue;
                }
            }
        }
        if let Ok(v) = token.parse::<f64>() {
            if v.is_finite() {
                values.push(v);
                labels.push(None);
            }
        }
    }
    (values, labels)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plot_line_parses_numbers_and_labels() {
        let (v, l) = parse_plot_line("1, 2.5  3\t-4");
        assert_eq!(v, vec![1.0, 2.5, 3.0, -4.0]);
        assert!(l.iter().all(|x| x.is_none()));

        let (v, l) = parse_plot_line("temp:23.5, hum:61");
        assert_eq!(v, vec![23.5, 61.0]);
        assert_eq!(l, vec![Some("temp".to_owned()), Some("hum".to_owned())]);

        let (v, l) = parse_plot_line("sensor=1.25 other=2");
        assert_eq!(v, vec![1.25, 2.0]);
        assert_eq!(l[0].as_deref(), Some("sensor"));

        let (v, _) = parse_plot_line("hello world");
        assert!(v.is_empty());

        let (v, _) = parse_plot_line("NaN inf 5");
        assert_eq!(v, vec![5.0]);
    }

    #[test]
    fn task_titles_are_human_readable() {
        assert_eq!(
            task_titles(TaskKind::InstallCore, "Arduino AVR Boards"),
            (
                "Arduino AVR Boards installed".into(),
                "Failed to install Arduino AVR Boards".into()
            )
        );
        assert_eq!(
            task_titles(TaskKind::InstallLibrary, "Servo@1.3.0"),
            (
                "Servo@1.3.0 installed".into(),
                "Failed to install Servo@1.3.0".into()
            )
        );
    }

    #[test]
    fn memory_summary_formats_sections() {
        let mem = vec![
            MemoryUsage {
                name: "text".into(),
                size: 444,
                max_size: 32256,
            },
            MemoryUsage {
                name: "data".into(),
                size: 9,
                max_size: 2048,
            },
        ];
        assert_eq!(
            memory_summary(&mem).as_deref(),
            Some("flash: 444 bytes (1%), RAM: 9 bytes (0%)")
        );
        assert!(memory_summary(&[]).is_none());
    }
}
