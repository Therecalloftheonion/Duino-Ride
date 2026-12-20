//! UI state types shared by the application controller and the view modules.

use crate::cli::CliConfigDump;
use crate::examples::ExamplesCatalog;
use crate::migrate::MigrationPlan;
use crate::model::*;
use crate::settings::Settings;
use crate::sketches::Sketch;
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::process::{Child, ChildStdin};
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SidebarView {
    Sketchbook,
    Boards,
    Libraries,
    Debug,
    Search,
}

impl SidebarView {
    pub const ALL: [SidebarView; 5] = [
        SidebarView::Sketchbook,
        SidebarView::Boards,
        SidebarView::Libraries,
        SidebarView::Debug,
        SidebarView::Search,
    ];

    pub fn title(self) -> &'static str {
        match self {
            SidebarView::Sketchbook => "SKETCHBOOK",
            SidebarView::Boards => "BOARDS MANAGER",
            SidebarView::Libraries => "LIBRARY MANAGER",
            SidebarView::Debug => "DEBUG",
            SidebarView::Search => "SEARCH",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            SidebarView::Sketchbook => "sketchbook",
            SidebarView::Boards => "boards-manager",
            SidebarView::Libraries => "library-manager",
            SidebarView::Debug => "debug",
            SidebarView::Search => "search",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BottomTab {
    Output,
    Problems,
    SerialMonitor,
    SerialPlotter,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Success,
    Warning,
    Error,
    Progress,
}

#[derive(Clone, Debug)]
pub struct Toast {
    pub id: u64,
    pub kind: ToastKind,
    pub title: String,
    pub detail: Option<String>,
    /// Context time (seconds) when the toast appeared.
    pub created: f64,
    /// Auto-dismiss after this many seconds (None = stays until closed).
    pub ttl: Option<f64>,
}

impl Toast {
    pub fn expired(&self, now: f64) -> bool {
        self.ttl.map(|t| now - self.created > t).unwrap_or(false)
    }
}

#[derive(Clone, Debug)]
pub struct BuildCache {
    pub sketch_dir: PathBuf,
    pub fqbn: String,
    pub options: BTreeMap<String, String>,
    pub build_path: PathBuf,
}

#[derive(Clone, Debug)]
pub struct OutputState {
    pub visible: bool,
    pub tab: BottomTab,
    pub text: String,
    pub diagnostics: Vec<Diagnostic>,
    pub memory: Vec<MemoryUsage>,
    pub last_build: Option<BuildCache>,
    /// Request the output text view to scroll to the bottom on the next frame.
    pub scroll_to_end: bool,
    /// Requests an active operation label ("Compiling...", "Uploading...").
    pub busy_label: Option<String>,
}

impl Default for OutputState {
    fn default() -> Self {
        Self {
            visible: false,
            tab: BottomTab::Output,
            text: String::new(),
            diagnostics: Vec::new(),
            memory: Vec::new(),
            last_build: None,
            scroll_to_end: false,
            busy_label: None,
        }
    }
}

impl OutputState {
    pub fn error_count(&self) -> usize {
        self.diagnostics
            .iter()
            .filter(|d| d.severity == Severity::Error)
            .count()
    }

    pub fn warning_count(&self) -> usize {
        self.diagnostics
            .iter()
            .filter(|d| d.severity == Severity::Warning)
            .count()
    }
}

#[derive(Clone, Debug, Default)]
pub struct BoardsManagerState {
    pub available: Vec<CorePlatform>,
    pub installed: Vec<CorePlatform>,
    pub loaded: bool,
    pub loading: bool,
    pub error: Option<String>,
    pub query: String,
    pub only_installed: bool,
    pub selected_versions: HashMap<String, String>,
}

#[derive(Clone, Debug, Default)]
pub struct LibraryManagerState {
    pub installed: Vec<Library>,
    pub results: Vec<Library>,
    pub loaded: bool,
    pub loading_installed: bool,
    pub loading_search: bool,
    pub error: Option<String>,
    pub query: String,
    pub last_search_query: String,
    /// Set when the query changed and a debounce timer should fire.
    pub pending_since: Option<Instant>,
    pub search_token: u64,
    pub selected_versions: HashMap<String, String>,
    pub only_installed: bool,
}

impl LibraryManagerState {
    pub fn installed_for(&self, name: &str) -> Option<&Library> {
        self.installed.iter().find(|l| l.name == name)
    }
}

#[derive(Clone, Debug, Default)]
pub struct SearchHit {
    pub path: PathBuf,
    pub line: usize,
    pub column: usize,
    pub preview: String,
    pub line_text: String,
}

#[derive(Clone, Debug)]
pub struct SearchState {
    pub query: String,
    pub case_sensitive: bool,
    pub results: Vec<SearchHit>,
    pub searched_query: String,
    pub truncated: bool,
}

impl Default for SearchState {
    fn default() -> Self {
        Self {
            query: String::new(),
            case_sensitive: false,
            results: Vec::new(),
            searched_query: String::new(),
            truncated: false,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct FindState {
    pub open: bool,
    pub show_replace: bool,
    pub query: String,
    pub replace: String,
    pub match_case: bool,
    pub whole_word: bool,
    pub focus_query: bool,
    pub active_index: Option<usize>,
}

pub struct SerialState {
    pub monitor_requested: bool,
    pub plotter_requested: bool,
    pub port_address: Option<String>,
    pub baud: u32,
    pub connected: bool,
    pub status: String,
    pub lines: Vec<String>,
    pub raw_rx: String,
    pub input: String,
    pub focus_input: bool,
    pub generation: u64,
    pub child: Option<Child>,
    pub stdin: Option<ChildStdin>,
    pub auto_scroll: bool,
    pub timestamp: bool,
    pub plot_samples: Vec<Vec<f64>>,
    pub plot_names: Vec<String>,
    pub plot_paused: bool,
}

impl Default for SerialState {
    fn default() -> Self {
        Self {
            monitor_requested: false,
            plotter_requested: false,
            port_address: None,
            baud: 9600,
            connected: false,
            status: String::new(),
            lines: Vec::new(),
            raw_rx: String::new(),
            input: String::new(),
            focus_input: false,
            generation: 0,
            child: None,
            stdin: None,
            auto_scroll: true,
            timestamp: false,
            plot_samples: Vec::new(),
            plot_names: Vec::new(),
            plot_paused: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum InputPurpose {
    RenameFile(PathBuf),
    SaveAsName(String),
    Message(String),
}

#[derive(Clone, Debug)]
pub enum ConfirmAction {
    DeleteSketch(PathBuf),
    OverwriteAddFile { src: PathBuf },
    DeleteFile(PathBuf),
    Quit,
}

/// Navigation/opening actions that first need unsaved-changes confirmation.
#[derive(Clone, Debug)]
pub enum PendingAction {
    NewSketch,
    OpenSketch(PathBuf),
    OpenExample(PathBuf),
    CloseSketch,
    CloseTab(usize),
    Quit,
    None,
}

#[derive(Clone, Debug)]
pub enum Dialog {
    Preferences {
        draft: Settings,
        urls_text: String,
        error: Option<String>,
    },
    About,
    BoardsConfig {
        draft: BoardsConfig,
        details: Option<BoardDetails>,
        loading_details: bool,
        error: Option<String>,
    },
    Input {
        title: String,
        label: String,
        value: String,
        purpose: InputPurpose,
        error: Option<String>,
        focus: bool,
    },
    Confirm {
        title: String,
        message: String,
        confirm_label: String,
        danger: bool,
        action: ConfirmAction,
    },
    Unsaved {
        action: PendingAction,
    },
    /// First-run / manual import of an existing Arduino IDE setup.
    Setup {
        plan: MigrationPlan,
        keep_both: bool,
        error: Option<String>,
    },
}

impl Dialog {
    pub fn title(&self) -> &str {
        match self {
            Dialog::Preferences { .. } => "Preferences",
            Dialog::About => "About Arduino Ride",
            Dialog::BoardsConfig { .. } => "Select Other Board and Port",
            Dialog::Input { title, .. } => title,
            Dialog::Confirm { title, .. } => title,
            Dialog::Unsaved { .. } => "Save Changes",
            Dialog::Setup { .. } => "Set up Arduino Ride",
        }
    }
}

/// Events sent from worker threads back to the UI thread.
pub enum AppEvent {
    BoardDetails {
        fqbn: String,
        result: Result<BoardDetails, String>,
    },
    BoardsRefreshed {
        boards: Result<Vec<Board>, String>,
        ports: Result<Vec<Port>, String>,
        config: Option<CliConfigDump>,
    },
    CoresRefreshed {
        result: Result<(Vec<CorePlatform>, Vec<CorePlatform>), String>,
    },
    CoresInstalledRefreshed {
        result: Result<Vec<CorePlatform>, String>,
    },
    LibrariesRefreshed {
        result: Result<Vec<Library>, String>,
    },
    LibrarySearchFinished {
        query: String,
        token: u64,
        result: Result<Vec<Library>, String>,
    },
    CompileFinished {
        clean: bool,
        export: bool,
        sketch_dir: PathBuf,
        toast_id: u64,
        result: Result<CompileOutcome, String>,
    },
    UploadFinished {
        sketch_dir: PathBuf,
        toast_id: u64,
        result: Result<UploadBundle, String>,
    },
    ArchiveFinished {
        archive: PathBuf,
        toast_id: u64,
        result: Result<crate::cli::TextOutput, String>,
    },
    UninstallFinished {
        toast_id: u64,
        result: Result<String, String>,
    },
    TaskFinished {
        key: String,
        toast_id: u64,
        kind: TaskKind,
        target: String,
        result: Result<crate::cli::TextOutput, String>,
    },
    ExamplesRefreshed(ExamplesCatalog),
    SerialData {
        generation: u64,
        text: String,
    },
    SerialError {
        generation: u64,
        text: String,
    },
    SerialStopped {
        generation: u64,
    },
}

pub struct UploadBundle {
    pub compile: Option<CompileOutcome>,
    pub upload: UploadOutcome,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskKind {
    InstallCore,
    RemoveCore,
    InstallLibrary,
    RemoveLibrary,
    UpgradeLibrary,
    InstallZip,
    UpdateIndexes,
    UpdateCoreIndex,
    UpdateLibraryIndex,
    BurnBootloader,
}

/// Data kept while an operation for a component runs.
#[derive(Clone, Debug, Default)]
pub struct ComponentTarget {
    pub id: String,
    pub name: String,
}

pub type BusyMap = HashMap<String, u64>;

pub fn busy_key_core(id: &str) -> String {
    format!("core:{id}")
}
pub fn busy_key_lib(name: &str) -> String {
    format!("lib:{name}")
}

/// Convenience aggregate for building the app context line in the status bar.
#[derive(Clone, Debug, Default)]
pub struct StatusInfo {
    pub message: String,
}

/// Data needed by the board selection helper.
#[derive(Clone, Debug, Default)]
pub struct BoardsData {
    pub boards: Vec<Board>,
    pub ports: Vec<Port>,
    pub config: Option<CliConfigDump>,
}

pub fn default_examples() -> ExamplesCatalog {
    ExamplesCatalog::default()
}

pub fn sketch_label(sketch: Option<&Sketch>) -> String {
    sketch
        .map(|s| s.name.clone())
        .unwrap_or_else(|| "No sketch".to_owned())
}
