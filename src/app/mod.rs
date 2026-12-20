//! Arduino Ride desktop application.

pub mod bottom;
pub mod controller;
pub mod dialogs;
pub mod editor;
pub mod fonts;
pub mod icons;
pub mod menu;
pub mod sidebar;
pub mod state;
pub mod theme;
pub mod toolbar;
pub mod ui;
pub mod widgets;
pub mod workspace;

use crate::cli::Cli;
use crate::examples::ExamplesCatalog;
use crate::model::*;
use crate::settings::Settings;
use crate::sketches::{Sketch, SketchTreeNode};
use eframe::egui;
use state::*;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender};
use std::time::Instant;
use theme::Palette;

pub struct ArduinoRideApp {
    pub config_dir: PathBuf,
    pub settings_file: PathBuf,
    pub settings: Settings,
    pub cli_config_file: PathBuf,
    pub external_cli_config: bool,
    pub cli: Option<Cli>,
    pub cli_version: Option<String>,
    pub cli_error: Option<String>,

    pub palette: Palette,
    pub last_system_dark: bool,
    pub last_theme_settings: (crate::settings::ThemeMode, f32, f32),

    pub tx: Sender<AppEvent>,
    pub rx: Receiver<AppEvent>,
    pub busy: BusyMap,
    pub now: f64,
    pub next_id: u64,
    pub toasts: Vec<Toast>,

    pub sketch: Option<Sketch>,
    pub open_files: Vec<OpenFile>,
    pub active_tab: Option<usize>,
    pub tree: SketchTreeNode,
    pub tree_root: PathBuf,
    pub expanded: HashSet<PathBuf>,
    pub tree_scanned_at: Option<Instant>,
    pub find: FindState,
    pub sidebar_open: bool,
    pub sidebar_view: SidebarView,
    pub output: OutputState,
    pub compiling: bool,
    pub uploading: bool,

    pub boards: Vec<Board>,
    pub ports: Vec<Port>,
    pub boards_config: BoardsConfig,
    pub board_details: HashMap<String, BoardDetails>,
    pub details_requested: HashSet<String>,
    pub cli_dump: Option<crate::cli::CliConfigDump>,
    pub boards_loading: bool,

    pub cores: BoardsManagerState,
    pub libraries: LibraryManagerState,
    pub search: SearchState,
    pub examples: ExamplesCatalog,
    pub examples_loaded: bool,
    pub serial: SerialState,
    pub dialog: Option<Dialog>,

    pub window_title: String,
    pub unsaved_root: PathBuf,
    pub has_unsaved_choice: bool,
    pub screenshot_counter: u32,
    pub startup_screenshot_requested: bool,
    pub demo_serial: bool,
    pub demo_last_emit: f64,
}

impl eframe::App for ArduinoRideApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.on_logic(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.render_ui(ui);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.shutdown();
    }
}
