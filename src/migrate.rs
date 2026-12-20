//! Migration and first-run setup: import settings, sketches, recent files,
//! board URLs, cores and libraries from an existing Arduino IDE installation,
//! and optionally uninstall the original IDE (never the user's sketchbook,
//! libraries or cores).

use crate::cli;
use crate::settings::{Settings, ThemeMode};
use crate::sketches::{self, Sketch, SketchTreeNode};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

// ----------------------------------------------------------------------
// Data model
// ----------------------------------------------------------------------

/// Preferences discovered in an original IDE, with `None` meaning "not set".
/// Applying a plan only overwrites settings that were actually found.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct ImportedPrefs {
    pub theme: Option<ThemeMode>,
    pub editor_font_size: Option<f32>,
    pub interface_scale: Option<f32>,
    pub compile_verbose: Option<bool>,
    pub compile_warnings: Option<String>,
    pub upload_verbose: Option<bool>,
    pub upload_verify: Option<bool>,
    pub upload_auto_verify: Option<bool>,
    pub sketchbook_show_all_files: Option<bool>,
    pub serial_baud: Option<u32>,
    pub serial_line_ending: Option<String>,
    pub serial_autoscroll: Option<bool>,
    pub serial_timestamp: Option<bool>,
    pub last_fqbn: Option<String>,
    pub last_board_name: Option<String>,
    pub last_port: Option<String>,
    pub last_programmer: Option<String>,
    pub last_sketch: Option<String>,
    pub sketchbook_dir: Option<String>,
    pub cli_data_dir: Option<String>,
    pub cli_builtin_libraries_dir: Option<String>,
    pub additional_urls: Option<Vec<String>>,
    #[serde(default)]
    pub recent_sketches: Vec<String>,
}

impl ImportedPrefs {
    /// Number of imported preference values (for UI summaries).
    pub fn value_count(&self) -> usize {
        let mut n = 0;
        macro_rules! count {
            ($($f:ident),*) => { $(if self.$f.is_some() { n += 1; })* };
        }
        count!(
            theme,
            editor_font_size,
            interface_scale,
            compile_verbose,
            compile_warnings,
            upload_verbose,
            upload_verify,
            upload_auto_verify,
            sketchbook_show_all_files,
            serial_baud,
            serial_line_ending,
            serial_autoscroll,
            serial_timestamp,
            last_fqbn,
            last_board_name,
            last_port,
            last_programmer,
            last_sketch,
            sketchbook_dir,
            cli_data_dir,
            cli_builtin_libraries_dir,
            additional_urls
        );
        n
    }

    /// Applies discovered values onto `settings`, leaving undiscovered fields
    /// untouched.
    pub fn apply_to(&self, s: &mut Settings) {
        if let Some(v) = self.theme {
            s.theme = v;
        }
        if let Some(v) = self.editor_font_size {
            s.editor_font_size = v;
        }
        if let Some(v) = self.interface_scale {
            s.interface_scale = v;
        }
        if let Some(v) = self.compile_verbose {
            s.compile_verbose = v;
        }
        if let Some(v) = &self.compile_warnings {
            s.compile_warnings = v.clone();
        }
        if let Some(v) = self.upload_verbose {
            s.upload_verbose = v;
        }
        if let Some(v) = self.upload_verify {
            s.upload_verify = v;
        }
        if let Some(v) = self.upload_auto_verify {
            s.upload_auto_verify = v;
        }
        if let Some(v) = self.sketchbook_show_all_files {
            s.sketchbook_show_all_files = v;
        }
        if let Some(v) = self.serial_baud {
            s.serial_baud = v;
            s.plotter_baud = v;
        }
        if let Some(v) = &self.serial_line_ending {
            s.serial_line_ending = v.clone();
        }
        if let Some(v) = self.serial_autoscroll {
            s.serial_autoscroll = v;
        }
        if let Some(v) = self.serial_timestamp {
            s.serial_timestamp = v;
        }
        if let Some(v) = &self.last_fqbn {
            s.last_fqbn = v.clone();
        }
        if let Some(v) = &self.last_board_name {
            s.last_board_name = v.clone();
        }
        if let Some(v) = &self.last_port {
            s.last_port = v.clone();
        }
        if let Some(v) = &self.last_programmer {
            s.last_programmer = v.clone();
        }
        if let Some(v) = &self.last_sketch {
            s.last_sketch = v.clone();
        }
        if let Some(v) = &self.sketchbook_dir {
            s.sketchbook_dir = v.clone();
        }
        if let Some(v) = &self.cli_data_dir {
            s.cli_data_dir = v.clone();
        }
        if let Some(v) = &self.cli_builtin_libraries_dir {
            s.cli_builtin_libraries_dir = v.clone();
        }
        if let Some(v) = &self.additional_urls {
            s.additional_urls = v.clone();
        }
        if self.last_fqbn.is_some() {
            s.last_board_options.clear();
        }
    }
}

/// A discovered installation of the original Arduino IDE that can be
/// uninstalled (the app itself, never user data).
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct OriginalIdeInstall {
    pub display_name: String,
    pub version: String,
    pub install_location: Option<PathBuf>,
    pub uninstall_command: Option<String>,
    pub quiet_uninstall_command: Option<String>,
    /// True when this is a folder-based/portable install (removed directly).
    pub portable: bool,
}

impl OriginalIdeInstall {
    pub fn describe(&self) -> String {
        let mut s = self.display_name.clone();
        if !self.version.is_empty() && !s.contains(&self.version) {
            s.push_str(&format!(" {}", self.version));
        }
        if let Some(dir) = &self.install_location {
            s.push_str(&format!(" ({})", dir.display()));
        }
        s
    }
}

/// Everything discovered from the original Arduino IDE / Arduino CLI.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct MigrationPlan {
    pub prefs: ImportedPrefs,
    /// Human-readable list of configuration sources found.
    pub sources: Vec<String>,
    pub user_dir: Option<PathBuf>,
    pub data_dir: Option<PathBuf>,
    pub builtin_libraries_dir: Option<PathBuf>,
    pub user_libraries: usize,
    pub builtin_libraries: usize,
    pub platform_libraries: usize,
    pub installed_cores: usize,
    pub sketches: usize,
    pub recent_sketches: usize,
    pub board_urls: usize,
    pub original_install: Option<OriginalIdeInstall>,
    /// True when something worth importing was found (config, cores or libraries).
    pub has_original_setup: bool,
}

impl MigrationPlan {
    pub fn total_libraries(&self) -> usize {
        self.user_libraries + self.builtin_libraries + self.platform_libraries
    }

    pub fn summary(&self) -> String {
        format!(
            "{} libraries ({} user), {} cores, {} sketches, {} board URLs",
            self.total_libraries(),
            self.user_libraries,
            self.installed_cores,
            self.sketches,
            self.board_urls
        )
    }

    pub fn has_any_data(&self) -> bool {
        self.has_original_setup
            || !self.sources.is_empty()
            || self.original_install.is_some()
            || self.prefs.value_count() > 0
    }

    pub fn can_uninstall_original(&self) -> bool {
        self.original_install.is_some()
    }
}

/// Where to look for an existing Arduino setup. Explicit fields make the
/// discovery testable without touching the real user profile.
#[derive(Clone, Debug)]
pub struct SearchPaths {
    pub home: PathBuf,
    pub appdata: Option<PathBuf>,
    pub local_appdata: Option<PathBuf>,
    pub program_files: Option<PathBuf>,
    pub ide_config_dirs: Vec<PathBuf>,
    pub original_install_override: Option<PathBuf>,
    pub detect_registry: bool,
}

impl SearchPaths {
    pub fn current() -> Self {
        let home = std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .map(PathBuf::from)
            .or_else(|| directories::UserDirs::new().map(|d| d.home_dir().to_path_buf()))
            .unwrap_or_else(|| PathBuf::from("."));
        let nonempty_env = |key: &str| {
            std::env::var(key)
                .ok()
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .map(PathBuf::from)
        };
        let appdata = nonempty_env("APPDATA");
        let local_appdata = nonempty_env("LOCALAPPDATA");
        let program_files = nonempty_env("ProgramFiles");

        let mut ide_config_dirs = Vec::new();
        if let Some(dir) = nonempty_env("ARDUINO_IDE_CONFIG_DIR") {
            ide_config_dirs.push(dir);
        } else {
            ide_config_dirs.push(home.join(".arduinoIDE"));
            if let Some(a) = &appdata {
                ide_config_dirs.push(a.join("arduino-ide"));
            }
            ide_config_dirs.push(home.join(".config").join("arduino-ide"));
            ide_config_dirs.push(
                home.join("Library")
                    .join("Application Support")
                    .join("arduino-ide"),
            );
        }
        Self {
            home,
            appdata,
            local_appdata,
            program_files,
            ide_config_dirs,
            original_install_override: nonempty_env("ARDUINO_IDE_INSTALL_DIR"),
            detect_registry: std::env::var_os("ARDUINO_RIDE_NO_IDE_DETECT").is_none(),
        }
    }
}

// ----------------------------------------------------------------------
// Discovery
// ----------------------------------------------------------------------

/// Discovers everything importable from the original Arduino IDE and CLI.
pub fn discover() -> MigrationPlan {
    discover_with(&SearchPaths::current())
}

pub fn discover_with(paths: &SearchPaths) -> MigrationPlan {
    let mut plan = MigrationPlan::default();
    let mut prefs = ImportedPrefs::default();
    let push_source = |plan: &mut MigrationPlan, text: String| {
        if !plan.sources.contains(&text) {
            plan.sources.push(text);
        }
    };

    // ---- Arduino IDE 2.x config directory --------------------------------
    let ide2_dir = paths.ide_config_dirs.iter().find(|dir| {
        dir.is_dir()
            && ["settings.json", "arduino-cli.yaml", "recent-sketches.json"]
                .iter()
                .any(|f| dir.join(f).is_file())
    });
    if let Some(dir) = ide2_dir {
        let settings_file = dir.join("settings.json");
        if settings_file.is_file() {
            if let Ok(text) = fs::read_to_string(&settings_file) {
                if let Some(value) = parse_jsonc(&text) {
                    extract_ide2_settings(&value, &mut prefs);
                    push_source(
                        &mut plan,
                        format!("Arduino IDE 2.x settings ({})", settings_file.display()),
                    );
                }
            }
        }
        let ide2_cli = dir.join("arduino-cli.yaml");
        if ide2_cli.is_file() {
            if let Ok(text) = fs::read_to_string(&ide2_cli) {
                let yaml = parse_cli_yaml(&text);
                if apply_cli_yaml(&yaml, &mut prefs) {
                    push_source(
                        &mut plan,
                        format!("Arduino IDE 2.x CLI config ({})", ide2_cli.display()),
                    );
                }
            }
        }
        let recents_file = dir.join("recent-sketches.json");
        if recents_file.is_file() {
            if let Ok(text) = fs::read_to_string(&recents_file) {
                let found = parse_recent_sketches(&text);
                if !found.is_empty() {
                    merge_unique(&mut prefs.recent_sketches, found);
                    push_source(
                        &mut plan,
                        format!("Arduino IDE recent sketches ({})", recents_file.display()),
                    );
                }
            }
        }
        let workspace_file = dir.join("recentworkspace.json");
        if workspace_file.is_file() && prefs.recent_sketches.is_empty() {
            if let Ok(text) = fs::read_to_string(&workspace_file) {
                let found = parse_recent_workspace(&text);
                if !found.is_empty() {
                    merge_unique(&mut prefs.recent_sketches, found);
                    push_source(
                        &mut plan,
                        format!(
                            "Arduino IDE recent workspaces ({})",
                            workspace_file.display()
                        ),
                    );
                }
            }
        }
        let pluggable = dir.join("pluggable-monitor-settings.json");
        if pluggable.is_file() && prefs.serial_baud.is_none() {
            if let Ok(text) = fs::read_to_string(&pluggable) {
                if let Some(baud) = parse_pluggable_baud(&text, &prefs) {
                    prefs.serial_baud = Some(baud);
                }
            }
        }
    }

    // ---- Arduino IDE 1.x preferences -------------------------------------
    if let Some(prefs_file) = find_ide1_prefs(paths) {
        if let Ok(text) = fs::read_to_string(&prefs_file) {
            let before = prefs.value_count();
            parse_ide1_prefs(&text, &mut prefs);
            if prefs.value_count() > before {
                push_source(
                    &mut plan,
                    format!("Arduino IDE 1.x preferences ({})", prefs_file.display()),
                );
            }
        }
    }

    // ---- Standard Arduino CLI config (when not already read from IDE 2.x) -
    if prefs.cli_data_dir.is_none() || prefs.cli_builtin_libraries_dir.is_none() {
        for candidate in standard_cli_configs(paths) {
            if candidate.is_file() {
                if let Ok(text) = fs::read_to_string(&candidate) {
                    let yaml = parse_cli_yaml(&text);
                    if apply_cli_yaml(&yaml, &mut prefs) {
                        push_source(
                            &mut plan,
                            format!("Arduino CLI config ({})", candidate.display()),
                        );
                    }
                }
                break;
            }
        }
    }

    // ---- Resolve directories ---------------------------------------------
    let data_dir = prefs
        .cli_data_dir
        .as_ref()
        .map(PathBuf::from)
        .unwrap_or_else(|| default_data_dir(paths));
    let user_dir = prefs
        .sketchbook_dir
        .as_ref()
        .map(PathBuf::from)
        .unwrap_or_else(|| default_user_dir(paths));
    let builtin_libraries_dir = prefs
        .cli_builtin_libraries_dir
        .as_ref()
        .map(PathBuf::from)
        .or_else(|| {
            let p = data_dir.join("libraries");
            if p.is_dir() {
                Some(p)
            } else {
                None
            }
        });

    // ---- Inventory existing cores, libraries and sketches ----------------
    let user_libraries = count_subdirs(&user_dir.join("libraries"));
    let mut builtin_paths = Vec::new();
    let data_libs = data_dir.join("libraries");
    if data_libs.is_dir() {
        builtin_paths.push(data_libs);
    }
    if let Some(dir) = &builtin_libraries_dir {
        if !builtin_paths.iter().any(|p| p == dir) {
            builtin_paths.push(dir.clone());
        }
    }
    let builtin_libraries = builtin_paths.iter().map(|p| count_subdirs(p)).sum();
    let platform_libraries = count_platform_libraries(&data_dir);
    let installed_cores = count_installed_cores(&data_dir);
    let sketches = if user_dir.is_dir() {
        count_sketch_nodes(&sketches::discover_sketchbook(&user_dir))
    } else {
        0
    };

    // ---- Normalize URL list and recents ----------------------------------
    if let Some(urls) = &mut prefs.additional_urls {
        urls.retain(|u| !u.trim().is_empty());
        if urls.is_empty() {
            prefs.additional_urls = None;
        }
    }
    prefs
        .recent_sketches
        .retain(|p| is_sketch_dir(Path::new(p)));
    dedup_strings(&mut prefs.recent_sketches);
    if prefs.last_sketch.is_none() {
        prefs.last_sketch = prefs.recent_sketches.first().cloned();
    }

    // ---- Original IDE install (for the optional uninstall choice) --------
    let original_install = if let Some(dir) = &paths.original_install_override {
        detect_portable_install(dir)
    } else {
        let mut found = if paths.detect_registry {
            detect_registry_install()
        } else {
            None
        };
        if found.is_none() {
            if let Some(apps) = &paths.local_appdata {
                found = detect_portable_install(&apps.join("Programs").join("Arduino IDE"));
            }
        }
        if found.is_none() {
            if let Some(pf) = &paths.program_files {
                found = detect_portable_install(&pf.join("Arduino IDE"));
            }
        }
        found
    };

    let has_original_setup = !plan.sources.is_empty()
        || original_install.is_some()
        || user_libraries > 0
        || installed_cores > 0
        || builtin_libraries > 0;

    // The imported setup must keep using the same sketchbook/libraries folder
    // so every existing sketch, library and core remains available.
    if prefs.sketchbook_dir.is_none() && (has_original_setup || user_dir.is_dir()) {
        prefs.sketchbook_dir = Some(user_dir.to_string_lossy().into_owned());
    }

    plan.prefs = prefs;
    plan.user_dir = Some(user_dir);
    plan.data_dir = Some(data_dir);
    plan.builtin_libraries_dir = builtin_libraries_dir;
    plan.user_libraries = user_libraries;
    plan.builtin_libraries = builtin_libraries;
    plan.platform_libraries = platform_libraries;
    plan.installed_cores = installed_cores;
    plan.sketches = sketches;
    plan.recent_sketches = plan.prefs.recent_sketches.len();
    plan.board_urls = plan
        .prefs
        .additional_urls
        .as_ref()
        .map(Vec::len)
        .unwrap_or(0);
    plan.original_install = original_install;
    plan.has_original_setup = has_original_setup;
    plan
}

fn find_ide1_prefs(paths: &SearchPaths) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(appdata) = &paths.appdata {
        candidates.push(appdata.join("Arduino").join("preferences.txt"));
    }
    candidates.push(paths.home.join(".arduino15").join("preferences.txt"));
    candidates.push(
        paths
            .home
            .join("Library")
            .join("Arduino15")
            .join("preferences.txt"),
    );
    candidates.into_iter().find(|p| p.is_file())
}

fn default_data_dir(paths: &SearchPaths) -> PathBuf {
    if cfg!(windows) {
        paths
            .local_appdata
            .clone()
            .unwrap_or_else(|| paths.home.clone())
            .join("Arduino15")
    } else if cfg!(target_os = "macos") {
        paths.home.join("Library").join("Arduino15")
    } else {
        paths.home.join(".arduino15")
    }
}

fn default_user_dir(paths: &SearchPaths) -> PathBuf {
    if cfg!(windows) || cfg!(target_os = "macos") {
        paths.home.join("Documents").join("Arduino")
    } else {
        paths.home.join("Arduino")
    }
}

fn standard_cli_configs(paths: &SearchPaths) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if cfg!(windows) {
        if let Some(local) = &paths.local_appdata {
            out.push(local.join("Arduino15").join("arduino-cli.yaml"));
        }
    } else if cfg!(target_os = "macos") {
        out.push(
            paths
                .home
                .join("Library")
                .join("Arduino15")
                .join("arduino-cli.yaml"),
        );
    } else {
        out.push(paths.home.join(".arduino15").join("arduino-cli.yaml"));
    }
    out.push(paths.home.join(".arduino15").join("arduino-cli.yaml"));
    out
}

// ----------------------------------------------------------------------
// Parsers
// ----------------------------------------------------------------------

/// Parses JSON with `//` / `/* */` comments and trailing commas (JSONC),
/// which Theia/VS Code settings files commonly use.
pub fn parse_jsonc(text: &str) -> Option<Value> {
    if let Ok(v) = serde_json::from_str::<Value>(text) {
        return Some(v);
    }
    let without_comments = strip_json_comments(text);
    let without_trailing_commas = strip_trailing_commas(&without_comments);
    serde_json::from_str::<Value>(&without_trailing_commas).ok()
}

fn strip_json_comments(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0usize;
    let mut in_string = false;
    while i < bytes.len() {
        let c = bytes[i] as char;
        if in_string {
            out.push(c);
            if c == '\\' && i + 1 < bytes.len() {
                i += 1;
                out.push(bytes[i] as char);
            } else if c == '"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        if c == '"' {
            in_string = true;
            out.push(c);
            i += 1;
            continue;
        }
        if c == '/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if c == '/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                if bytes[i] == b'\n' {
                    out.push('\n');
                }
                i += 1;
            }
            i = (i + 2).min(bytes.len());
            continue;
        }
        // Preserve UTF-8 bytes verbatim rather than treating them as Latin-1.
        if bytes[i] < 0x80 {
            out.push(c);
            i += 1;
        } else {
            let ch = text[i..].chars().next().unwrap_or('\u{fffd}');
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

fn strip_trailing_commas(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0usize;
    let mut in_string = false;
    while i < chars.len() {
        let c = chars[i];
        if in_string {
            out.push(c);
            if c == '\\' && i + 1 < chars.len() {
                i += 1;
                out.push(chars[i]);
            } else if c == '"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        if c == '"' {
            in_string = true;
            out.push(c);
            i += 1;
            continue;
        }
        if c == ',' {
            let mut j = i + 1;
            while j < chars.len() && chars[j].is_whitespace() {
                j += 1;
            }
            if j < chars.len() && (chars[j] == '}' || chars[j] == ']') {
                i += 1;
                continue;
            }
        }
        out.push(c);
        i += 1;
    }
    out
}

fn extract_ide2_settings(v: &Value, prefs: &mut ImportedPrefs) {
    let get = |key: &str| v.get(key);
    if let Some(theme_name) = get("workbench.colorTheme").and_then(Value::as_str) {
        let lower = theme_name.to_ascii_lowercase();
        let mode = if lower.contains("light") {
            Some(ThemeMode::Light)
        } else if lower.contains("dark") {
            Some(ThemeMode::Dark)
        } else if lower == "arduino-theme" || lower == "default" {
            Some(ThemeMode::Light)
        } else if lower.contains("system") || lower.contains("auto") {
            Some(ThemeMode::System)
        } else {
            None
        };
        if let Some(mode) = mode {
            prefs.theme = Some(mode);
        }
    }
    if let Some(size) = get("editor.fontSize").and_then(Value::as_f64) {
        prefs.editor_font_size = Some((size as f32).clamp(9.0, 36.0));
    }
    let zoom = get("arduino.window.zoomLevel")
        .or_else(|| get("window.zoomLevel"))
        .and_then(Value::as_f64);
    if let Some(zoom) = zoom {
        // VS Code zoom levels are exponential (1.2^level).
        let scale = 100.0 * 1.2f32.powf(zoom as f32);
        prefs.interface_scale = Some(((scale * 10.0).round() / 10.0).clamp(75.0, 150.0));
    }
    macro_rules! bool_pref {
        ($key:literal, $field:ident) => {
            if let Some(b) = get($key).and_then(Value::as_bool) {
                prefs.$field = Some(b);
            }
        };
    }
    bool_pref!("arduino.compile.verbose", compile_verbose);
    bool_pref!("arduino.upload.verbose", upload_verbose);
    bool_pref!("arduino.upload.verify", upload_verify);
    bool_pref!("arduino.upload.autoVerify", upload_auto_verify);
    bool_pref!("arduino.sketchbook.showAllFiles", sketchbook_show_all_files);
    bool_pref!("arduino.monitor.serial.autoscroll", serial_autoscroll);
    bool_pref!("arduino.monitor.serial.timestamp", serial_timestamp);
    if let Some(w) = get("arduino.compile.warnings").and_then(Value::as_str) {
        match w.to_ascii_lowercase().as_str() {
            "none" => prefs.compile_warnings = Some("None".to_owned()),
            "default" => prefs.compile_warnings = Some("Default".to_owned()),
            "more" => prefs.compile_warnings = Some("More".to_owned()),
            "all" => prefs.compile_warnings = Some("All".to_owned()),
            _ => {}
        }
    }
    if let Some(blob) = get("arduino.sketchbook.inoBlueprint").and_then(Value::as_str) {
        let _ = blob; // No dedicated blueprint setting in Arduino Ride yet.
    }
}

fn yaml_lookup<'a>(v: &'a serde_yaml::Value, path: &[&str]) -> Option<&'a serde_yaml::Value> {
    let mut cur = v;
    for key in path {
        let key = serde_yaml::Value::String((*key).to_owned());
        cur = cur.as_mapping()?.get(&key)?;
    }
    Some(cur)
}

fn yaml_nonempty_string(v: &serde_yaml::Value, path: &[&str]) -> Option<String> {
    let s = yaml_lookup(v, path)?.as_str()?.trim();
    if s.is_empty() {
        None
    } else {
        Some(s.to_owned())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CliYamlData {
    pub additional_urls: Vec<String>,
    pub data_dir: Option<String>,
    pub user_dir: Option<String>,
    pub builtin_libraries: Option<String>,
}

pub fn parse_cli_yaml(text: &str) -> CliYamlData {
    let Ok(v) = serde_yaml::from_str::<serde_yaml::Value>(text) else {
        return CliYamlData::default();
    };
    let additional_urls = yaml_lookup(&v, &["board_manager", "additional_urls"])
        .and_then(|u| u.as_sequence())
        .map(|seq| {
            seq.iter()
                .filter_map(|x| x.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    CliYamlData {
        additional_urls,
        data_dir: yaml_nonempty_string(&v, &["directories", "data"]),
        user_dir: yaml_nonempty_string(&v, &["directories", "user"]),
        builtin_libraries: yaml_nonempty_string(&v, &["directories", "builtin", "libraries"]),
    }
}

fn apply_cli_yaml(yaml: &CliYamlData, prefs: &mut ImportedPrefs) -> bool {
    let mut changed = false;
    if !yaml.additional_urls.is_empty() {
        let mut urls = prefs.additional_urls.clone().unwrap_or_default();
        for u in &yaml.additional_urls {
            if !urls.contains(u) {
                urls.push(u.clone());
                changed = true;
            }
        }
        prefs.additional_urls = Some(urls);
    }
    if let Some(d) = &yaml.data_dir {
        if prefs.cli_data_dir.is_none() {
            prefs.cli_data_dir = Some(d.clone());
            changed = true;
        }
    }
    if let Some(u) = &yaml.user_dir {
        if prefs.sketchbook_dir.is_none() {
            prefs.sketchbook_dir = Some(u.clone());
            changed = true;
        }
    }
    if let Some(b) = &yaml.builtin_libraries {
        if prefs.cli_builtin_libraries_dir.is_none() {
            prefs.cli_builtin_libraries_dir = Some(b.clone());
            changed = true;
        }
    }
    changed
}

/// Parses Arduino IDE 1.x `preferences.txt` into `prefs`, filling values that
/// were not already discovered from the 2.x configuration.
pub fn parse_ide1_prefs(text: &str, prefs: &mut ImportedPrefs) {
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with('[') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let value = value.trim();
        if value.is_empty() {
            continue;
        }
        match key {
            "sketchbook.path" => {
                if prefs.sketchbook_dir.is_none() {
                    prefs.sketchbook_dir = Some(value.to_owned());
                }
            }
            "board" => {
                if prefs.last_fqbn.is_none() {
                    prefs.last_fqbn = Some(value.to_owned());
                    prefs.last_board_name =
                        Some(value.rsplit(':').next().unwrap_or(value).replace('_', " "));
                }
            }
            "serial.port" => {
                if prefs.last_port.is_none() {
                    prefs.last_port = Some(value.to_owned());
                }
            }
            "upload.using" => {
                if prefs.last_programmer.is_none()
                    && !matches!(
                        value.to_ascii_lowercase().as_str(),
                        "default" | "bootloader"
                    )
                {
                    prefs.last_programmer = Some(value.to_owned());
                }
            }
            "upload.verify" => {
                prefs.upload_verify = prefs.upload_verify.or_else(|| parse_bool(value));
            }
            "build.verbose" => {
                prefs.compile_verbose = prefs.compile_verbose.or_else(|| parse_bool(value));
            }
            "upload.verbose" => {
                prefs.upload_verbose = prefs.upload_verbose.or_else(|| parse_bool(value));
            }
            "editor.font.size" => {
                if prefs.editor_font_size.is_none() {
                    if let Ok(v) = value.parse::<f32>() {
                        prefs.editor_font_size = Some(v.clamp(9.0, 36.0));
                    }
                }
            }
            "compiler.warning.level" => {
                if prefs.compile_warnings.is_none() {
                    let mapped = match value.to_ascii_lowercase().as_str() {
                        "none" | "0" => Some("None"),
                        "default" | "1" => Some("Default"),
                        "more" | "2" => Some("More"),
                        "all" | "3" => Some("All"),
                        _ => None,
                    };
                    if let Some(w) = mapped {
                        prefs.compile_warnings = Some(w.to_owned());
                    }
                }
            }
            "board_manager.additional_urls" => {
                if prefs.additional_urls.is_none() {
                    let urls: Vec<String> = value
                        .split(|c: char| c.is_whitespace() || c == ',')
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                        .collect();
                    if !urls.is_empty() {
                        prefs.additional_urls = Some(urls);
                    }
                }
            }
            _ => {}
        }
    }
}

fn parse_bool(value: &str) -> Option<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => Some(true),
        "false" | "0" | "no" | "off" => Some(false),
        _ => None,
    }
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hi = (bytes[i + 1] as char).to_digit(16);
            let lo = (bytes[i + 2] as char).to_digit(16);
            if let (Some(h), Some(l)) = (hi, lo) {
                out.push(((h << 4) | l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Converts a `file://` URI (as used by Arduino IDE's recent lists) into a
/// local path, or accepts a plain filesystem path.
pub fn file_uri_to_path(uri: &str) -> Option<PathBuf> {
    let uri = uri.trim();
    if uri.is_empty() {
        return None;
    }
    let Some(rest) = uri.strip_prefix("file://") else {
        return Some(PathBuf::from(uri));
    };
    let decoded = percent_decode(rest);
    if cfg!(windows) {
        // file:///C:/foo/bar -> /C:/foo/bar
        if let Some(stripped) = decoded.strip_prefix('/') {
            let bytes = stripped.as_bytes();
            if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
                return Some(PathBuf::from(stripped.replace('/', "\\")));
            }
            // UNC file://server/share -> //server/share (no leading slash handled below)
            if decoded.starts_with("//") {
                return Some(PathBuf::from(decoded.replace('/', "\\")));
            }
            return Some(PathBuf::from(decoded.replace('/', "\\")));
        }
        // file://server/share/path -> server/share/path
        return Some(PathBuf::from(format!("\\\\{}", decoded.replace('/', "\\"))));
    } else {
        Some(PathBuf::from(decoded))
    }
}

/// Parses `recent-sketches.json`: a map of file URI -> last-opened timestamp.
/// Returns valid sketch folders ordered newest first.
pub fn parse_recent_sketches(text: &str) -> Vec<String> {
    let Ok(v) = parse_jsonc(text).ok_or(()) else {
        return Vec::new();
    };
    let mut entries: Vec<(f64, PathBuf)> = Vec::new();
    if let Some(map) = v.as_object() {
        for (uri, ts) in map {
            let Some(path) = file_uri_to_path(uri) else {
                continue;
            };
            let ts = ts.as_f64().unwrap_or(0.0);
            if is_sketch_dir(&path) {
                entries.push((ts, path));
            }
        }
    } else if let Some(arr) = v.as_array() {
        for (idx, item) in arr.iter().enumerate() {
            if let Some(uri) = item.as_str() {
                if let Some(path) = file_uri_to_path(uri) {
                    if is_sketch_dir(&path) {
                        entries.push((-(idx as f64), path));
                    }
                }
            }
        }
    }
    entries.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut out: Vec<String> = Vec::new();
    for (_, path) in entries {
        let s = path.to_string_lossy().into_owned();
        if !out.contains(&s) {
            out.push(s);
        }
    }
    out
}

fn parse_recent_workspace(text: &str) -> Vec<String> {
    let Some(v) = parse_jsonc(text) else {
        return Vec::new();
    };
    let Some(roots) = v.get("recentRoots").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in roots {
        let Some(uri) = item.as_str() else {
            continue;
        };
        if let Some(path) = file_uri_to_path(uri) {
            if is_sketch_dir(&path) {
                let s = path.to_string_lossy().into_owned();
                if !out.contains(&s) {
                    out.push(s);
                }
            }
        }
    }
    out
}

fn parse_pluggable_baud(text: &str, prefs: &ImportedPrefs) -> Option<u32> {
    let v: Value = serde_json::from_str(text).ok()?;
    let map = v.as_object()?;
    let read_baud = |entry: &Value| -> Option<u32> {
        entry
            .get("baudrate")
            .and_then(|b| b.get("selectedValue"))
            .and_then(Value::as_str)
            .and_then(|s| s.parse::<u32>().ok())
            .filter(|b| *b > 0)
    };
    // Prefer the entry matching the selected board/port, if any.
    if let (Some(fqbn), Some(port)) = (&prefs.last_fqbn, &prefs.last_port) {
        let exact = format!("{fqbn}-{port}-serial");
        if let Some(entry) = map.get(&exact) {
            if let Some(b) = read_baud(entry) {
                return Some(b);
            }
        }
        for (key, entry) in map {
            if key.starts_with(fqbn) {
                if let Some(b) = read_baud(entry) {
                    return Some(b);
                }
            }
        }
    }
    map.values().find_map(read_baud)
}

fn is_sketch_dir(path: &Path) -> bool {
    Sketch::load(path).is_ok()
}

fn merge_unique(target: &mut Vec<String>, items: Vec<String>) {
    for item in items {
        if !target.iter().any(|x| same_string_path(x, &item)) {
            target.push(item);
        }
    }
}

fn same_string_path(a: &str, b: &str) -> bool {
    crate::settings::paths_equal(Path::new(a), Path::new(b))
}

fn dedup_strings(items: &mut Vec<String>) {
    let mut out: Vec<String> = Vec::new();
    for item in items.drain(..) {
        if !out.iter().any(|x| same_string_path(x, &item)) {
            out.push(item);
        }
    }
    *items = out;
}

// ----------------------------------------------------------------------
// Inventory helpers
// ----------------------------------------------------------------------

fn count_subdirs(dir: &Path) -> usize {
    let Ok(rd) = fs::read_dir(dir) else {
        return 0;
    };
    rd.filter_map(Result::ok)
        .filter(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            !name.starts_with('.') && e.path().is_dir()
        })
        .count()
}

fn count_platform_libraries(data_dir: &Path) -> usize {
    let mut count = 0usize;
    let Ok(packages) = fs::read_dir(data_dir.join("packages")) else {
        return 0;
    };
    for pkg in packages.filter_map(Result::ok) {
        let Ok(arches) = fs::read_dir(pkg.path().join("hardware")) else {
            continue;
        };
        for arch in arches.filter_map(Result::ok) {
            let Ok(versions) = fs::read_dir(arch.path()) else {
                continue;
            };
            for version in versions.filter_map(Result::ok) {
                count += count_subdirs(&version.path().join("libraries"));
            }
        }
    }
    count
}

fn count_installed_cores(data_dir: &Path) -> usize {
    let mut count = 0usize;
    let Ok(packages) = fs::read_dir(data_dir.join("packages")) else {
        return 0;
    };
    for pkg in packages.filter_map(Result::ok) {
        let Ok(arches) = fs::read_dir(pkg.path().join("hardware")) else {
            continue;
        };
        for arch in arches.filter_map(Result::ok) {
            let Ok(versions) = fs::read_dir(arch.path()) else {
                continue;
            };
            for version in versions.filter_map(Result::ok) {
                let p = version.path();
                if p.is_dir()
                    && (p.join("platform.txt").is_file() || p.join("boards.txt").is_file())
                {
                    count += 1;
                }
            }
        }
    }
    count
}

fn count_sketch_nodes(node: &SketchTreeNode) -> usize {
    let mut n = 0;
    for child in &node.children {
        if child.is_sketch {
            n += 1;
        } else {
            n += count_sketch_nodes(child);
        }
    }
    n
}

// ----------------------------------------------------------------------
// Applying a plan
// ----------------------------------------------------------------------

/// Copies imported values into `settings` and merges recently opened sketches.
pub fn apply_plan_to_settings(plan: &MigrationPlan, settings: &mut Settings) {
    plan.prefs.apply_to(settings);
    let mut merged = plan.prefs.recent_sketches.clone();
    for existing in &settings.recent_sketches {
        if !merged.iter().any(|x| same_string_path(x, existing)) {
            merged.push(existing.clone());
        }
    }
    merged.truncate(15);
    settings.recent_sketches = merged;
    if settings.last_sketch.is_empty() {
        if let Some(last) = &plan.prefs.last_sketch {
            settings.last_sketch = last.clone();
        }
    }
}

/// Writes the managed `arduino-cli.yaml` from settings, including any
/// imported data/builtin-library directories.
pub fn sync_cli_config(settings: &Settings, config_file: &Path) -> io::Result<()> {
    cli::write_cli_config_dirs(
        config_file,
        settings.cli_data_path().as_deref(),
        Some(&settings.sketchbook_path()),
        settings.cli_builtin_libraries_path().as_deref(),
        &settings.additional_urls,
    )
}

// ----------------------------------------------------------------------
// Original Arduino IDE detection and uninstall
// ----------------------------------------------------------------------

/// Recognizes a portable/folder-based Arduino IDE installation.
pub fn detect_portable_install(dir: &Path) -> Option<OriginalIdeInstall> {
    let dir = if dir.is_file() {
        dir.parent()?.to_path_buf()
    } else {
        dir.to_path_buf()
    };
    if !dir.is_dir() {
        return None;
    }
    let exe = dir.join("Arduino IDE.exe");
    if !exe.is_file() {
        return None;
    }
    // Guard against matching something unrelated that merely has a similarly named exe.
    let looks_like_ide = exe
        .file_name()
        .map(|n| n == "Arduino IDE.exe")
        .unwrap_or(false);
    if !looks_like_ide {
        return None;
    }
    Some(OriginalIdeInstall {
        display_name: "Arduino IDE".to_owned(),
        version: "portable".to_owned(),
        install_location: Some(crate::sketches::clean_path(&dir)),
        uninstall_command: None,
        quiet_uninstall_command: None,
        portable: true,
    })
}

#[cfg(windows)]
fn detect_registry_install() -> Option<OriginalIdeInstall> {
    use winreg::enums::{
        HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY,
    };
    use winreg::RegKey;

    let roots: [(*mut std::ffi::c_void, &str, u32); 3] = [
        (
            HKEY_CURRENT_USER,
            r"Software\Microsoft\Windows\CurrentVersion\Uninstall",
            KEY_READ,
        ),
        (
            HKEY_LOCAL_MACHINE,
            r"Software\Microsoft\Windows\CurrentVersion\Uninstall",
            KEY_READ | KEY_WOW64_64KEY,
        ),
        (
            HKEY_LOCAL_MACHINE,
            r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
            KEY_READ | KEY_WOW64_32KEY,
        ),
    ];
    let mut best: Option<(u32, OriginalIdeInstall)> = None;
    for (root, path, flags) in roots {
        let Ok(key) = RegKey::predef(root).open_subkey_with_flags(path, flags) else {
            continue;
        };
        for sub_name in key.enum_keys().flatten() {
            let Ok(sub) = key.open_subkey_with_flags(&sub_name, flags) else {
                continue;
            };
            let display_name: String = sub.get_value("DisplayName").unwrap_or_default();
            let lower = display_name.to_ascii_lowercase();
            if !(lower == "arduino ide" || lower.starts_with("arduino ide 2")) {
                continue;
            }
            let version: String = sub.get_value("DisplayVersion").unwrap_or_default();
            let uninstall: Option<String> = sub
                .get_value::<String, _>("UninstallString")
                .ok()
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty());
            let quiet: Option<String> = sub
                .get_value::<String, _>("QuietUninstallString")
                .ok()
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty());
            let display_icon: String = sub.get_value("DisplayIcon").unwrap_or_default();
            let install_location: Option<PathBuf> = sub
                .get_value::<String, _>("InstallLocation")
                .ok()
                .map(|s| s.trim().trim_matches('"').to_owned())
                .filter(|s| !s.is_empty())
                .map(PathBuf::from)
                .or_else(|| {
                    derive_install_location(&display_icon, uninstall.as_deref(), quiet.as_deref())
                });
            let info = OriginalIdeInstall {
                display_name,
                version,
                install_location,
                uninstall_command: uninstall,
                quiet_uninstall_command: quiet,
                portable: false,
            };
            let mut score = 0u32;
            if info
                .install_location
                .as_ref()
                .map(|p| p.exists())
                .unwrap_or(false)
            {
                score += 4;
            }
            if info.quiet_uninstall_command.is_some() {
                score += 2;
            }
            if info.uninstall_command.is_some() {
                score += 1;
            }
            if best.as_ref().map(|(s, _)| score > *s).unwrap_or(true) {
                best = Some((score, info));
            }
        }
    }
    best.map(|(_, info)| info)
}

#[cfg(not(windows))]
fn detect_registry_install() -> Option<OriginalIdeInstall> {
    None
}

fn derive_install_location(
    display_icon: &str,
    uninstall: Option<&str>,
    quiet: Option<&str>,
) -> Option<PathBuf> {
    for candidate in [Some(display_icon), uninstall, quiet].into_iter().flatten() {
        let candidate = candidate.trim();
        if candidate.is_empty() {
            continue;
        }
        let (program, _) = split_command_line(candidate);
        let exe = PathBuf::from(program);
        if exe.is_file() {
            return exe.parent().map(Path::to_path_buf);
        }
    }
    None
}

/// Splits a Windows command line such as
/// `"C:\Program Files\Arduino IDE\Uninstall Arduino IDE.exe" /S`
/// into the executable and its arguments.
pub fn split_command_line(command: &str) -> (String, Vec<String>) {
    let mut parts: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    for c in command.chars() {
        if c == '"' {
            in_quotes = !in_quotes;
            continue;
        }
        if c.is_whitespace() && !in_quotes {
            if !current.is_empty() {
                parts.push(std::mem::take(&mut current));
            }
            continue;
        }
        current.push(c);
    }
    if !current.is_empty() {
        parts.push(current);
    }
    if parts.is_empty() {
        return (String::new(), Vec::new());
    }
    let program = parts.remove(0);
    (program, parts)
}

fn validate_portable_ide_dir(dir: &Path) -> Result<(), String> {
    if !dir.is_dir() {
        return Err(format!("Arduino IDE folder not found: {}", dir.display()));
    }
    let exe = dir.join("Arduino IDE.exe");
    if !exe.is_file() {
        return Err(format!(
            "Refusing to uninstall: {} does not contain Arduino IDE.exe",
            dir.display()
        ));
    }
    Ok(())
}

/// Uninstalls the original Arduino IDE application.
///
/// This never removes the sketchbook, libraries, `Arduino15` data directory or
/// the IDE config files that were imported. For registered installations the
/// official uninstaller is used. `allow_interactive` allows a non-quiet
/// uninstaller (which may show its own window) to run.
pub fn uninstall_original_ide(
    install: &OriginalIdeInstall,
    allow_interactive: bool,
) -> Result<String, String> {
    if install.portable {
        let Some(dir) = install.install_location.as_ref() else {
            return Err("The portable Arduino IDE folder is unknown.".to_owned());
        };
        validate_portable_ide_dir(dir)?;
        fs::remove_dir_all(dir).map_err(|e| {
            format!(
                "Could not remove the Arduino IDE folder {}: {e}",
                dir.display()
            )
        })?;
        return Ok(format!(
            "Removed the Arduino IDE application folder ({}). Your sketchbook, libraries and cores were kept.",
            dir.display()
        ));
    }

    let command = if let Some(q) = install
        .quiet_uninstall_command
        .as_ref()
        .filter(|s| !s.trim().is_empty())
    {
        q.clone()
    } else if allow_interactive {
        install
            .uninstall_command
            .clone()
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| "No uninstaller command was found for Arduino IDE.".to_owned())?
    } else {
        return Err(
            "The Arduino IDE uninstaller requires interaction; run setup interactively or uninstall it from Windows Settings."
                .to_owned(),
        );
    };
    let (program, args) = split_command_line(&command);
    if program.is_empty() {
        return Err("The Arduino IDE uninstall command is empty.".to_owned());
    }
    let mut cmd = Command::new(&program);
    cmd.args(&args);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    let status = cmd
        .status()
        .map_err(|e| format!("Could not start the Arduino IDE uninstaller `{program}`: {e}"))?;
    if !status.success() {
        return Err(format!(
            "The Arduino IDE uninstaller exited with an error ({status})."
        ));
    }
    // NSIS uninstallers sometimes finish asynchronously; give the folder a
    // moment to disappear before reporting.
    if let Some(dir) = &install.install_location {
        for _ in 0..40 {
            if !dir.exists() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
    }
    Ok(
        "Original Arduino IDE uninstalled. Your sketchbook, libraries and cores were kept."
            .to_owned(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "arduino-ride-migrate-{tag}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn make_sketch(dir: &Path, name: &str) {
        let d = dir.join(name);
        fs::create_dir_all(&d).unwrap();
        fs::write(
            d.join(format!("{name}.ino")),
            "void setup(){} void loop(){}",
        )
        .unwrap();
    }

    fn make_fake_arduino_setup(
        root: &Path,
        with_registry: bool,
    ) -> (SearchPaths, PathBuf, PathBuf) {
        let home = root.join("home");
        let appdata = root.join("appdata");
        let local = root.join("local");
        let ide_cfg = home.join(".arduinoIDE");
        let user = home.join("Documents").join("Arduino");
        let data = local.join("Arduino15");
        fs::create_dir_all(&ide_cfg).unwrap();
        fs::create_dir_all(user.join("libraries").join("Servo")).unwrap();
        fs::create_dir_all(user.join("libraries").join("FastLED")).unwrap();
        fs::create_dir_all(data.join("libraries").join("EEPROM")).unwrap();
        fs::create_dir_all(
            data.join("packages")
                .join("arduino")
                .join("hardware")
                .join("avr")
                .join("1.8.8"),
        )
        .unwrap();
        fs::write(
            data.join("packages/arduino/hardware/avr/1.8.8/platform.txt"),
            "name=Arduino AVR",
        )
        .unwrap();
        fs::create_dir_all(data.join("packages/esp32/hardware/esp32/3.0.0/libraries/WiFi"))
            .unwrap();
        fs::write(
            data.join("packages/esp32/hardware/esp32/3.0.0/boards.txt"),
            "esp32.name=ESP32",
        )
        .unwrap();
        make_sketch(&user, "Blink");
        make_sketch(&user, "MySensor");
        make_sketch(&home.join("Elsewhere"), "OtherSketch");

        fs::write(
            ide_cfg.join("settings.json"),
            r#"{
              // JSONC comments and trailing commas are accepted
              "workbench.colorTheme": "arduino-theme-light",
              "editor.fontSize": 17,
              "arduino.window.zoomLevel": 1,
              "arduino.compile.verbose": true,
              "arduino.compile.warnings": "all",
              "arduino.upload.verify": true,
              "arduino.upload.verbose": true,
              "arduino.upload.autoVerify": false,
              "arduino.sketchbook.showAllFiles": true,
            }"#,
        )
        .unwrap();
        fs::write(
            ide_cfg.join("arduino-cli.yaml"),
            format!(
                "board_manager:\n  additional_urls:\n    - https://example.com/esp32.json\n    - https://example.com/other.json\ndirectories:\n  data: {}\n  user: {}\n  builtin:\n    libraries: {}\nlocale: en\n",
                data.display(),
                user.display(),
                data.join("libraries").display()
            ),
        )
        .unwrap();
        let other_uri = format!(
            "file:///{}",
            home.join("Elsewhere")
                .join("OtherSketch")
                .to_string_lossy()
                .replace('\\', "%5C")
                .replace(':', "%3A")
        );
        fs::write(
            ide_cfg.join("recent-sketches.json"),
            format!(
                "{{\n  \"{}\": 100.5,\n  \"file:///nonexistent/sketch\": 999.0,\n  \"{}\": 50\n}}",
                other_uri,
                format!(
                    "file:///{}",
                    user.join("Blink")
                        .to_string_lossy()
                        .replace('\\', "/")
                        .replace(':', "%3A")
                )
            ),
        )
        .unwrap();
        fs::write(
            ide_cfg.join("pluggable-monitor-settings.json"),
            r#"{"arduino:avr:uno-COM3-serial":{"baudrate":{"selectedValue":"115200"}}}"#,
        )
        .unwrap();

        let install_dir = root.join("Programs").join("Arduino IDE");
        if with_registry {
            fs::create_dir_all(&install_dir).unwrap();
            fs::write(install_dir.join("Arduino IDE.exe"), b"fake").unwrap();
        }
        let override_dir = if with_registry {
            Some(install_dir.clone())
        } else {
            None
        };
        (
            SearchPaths {
                home,
                appdata: Some(appdata),
                local_appdata: Some(local),
                program_files: None,
                ide_config_dirs: vec![ide_cfg],
                original_install_override: override_dir,
                detect_registry: false,
            },
            data,
            user,
        )
    }

    #[test]
    fn discovers_ide2_settings_cli_config_and_inventory() {
        let root = temp_dir("discover");
        let (paths, data, user) = make_fake_arduino_setup(&root, true);
        let plan = discover_with(&paths);
        assert!(plan.has_original_setup);
        assert_eq!(plan.prefs.theme, Some(ThemeMode::Light));
        assert_eq!(plan.prefs.editor_font_size, Some(17.0));
        assert_eq!(plan.prefs.interface_scale, Some(120.0));
        assert_eq!(plan.prefs.compile_verbose, Some(true));
        assert_eq!(plan.prefs.compile_warnings.as_deref(), Some("All"));
        assert_eq!(plan.prefs.upload_verbose, Some(true));
        assert_eq!(plan.prefs.upload_verify, Some(true));
        assert_eq!(plan.prefs.upload_auto_verify, Some(false));
        assert_eq!(plan.prefs.sketchbook_show_all_files, Some(true));
        assert_eq!(plan.prefs.serial_baud, Some(115200));
        assert_eq!(plan.user_dir.as_deref(), Some(user.as_path()));
        assert_eq!(plan.data_dir.as_deref(), Some(data.as_path()));
        assert_eq!(
            plan.prefs.additional_urls,
            Some(vec![
                "https://example.com/esp32.json".to_owned(),
                "https://example.com/other.json".to_owned()
            ])
        );
        assert_eq!(plan.user_libraries, 2);
        assert_eq!(plan.builtin_libraries, 1);
        assert_eq!(plan.platform_libraries, 1);
        assert_eq!(plan.installed_cores, 2);
        assert_eq!(plan.sketches, 2);
        assert_eq!(plan.recent_sketches, 2);
        assert_eq!(plan.board_urls, 2);
        // Newest valid recent sketch comes first; non-existent entries are skipped.
        assert!(plan.prefs.recent_sketches[0].ends_with("OtherSketch"));
        assert!(plan.prefs.recent_sketches[1].ends_with("Blink"));
        assert!(plan
            .prefs
            .last_sketch
            .as_ref()
            .unwrap()
            .ends_with("OtherSketch"));
        let install = plan
            .original_install
            .as_ref()
            .expect("fake portable install");
        assert!(install.portable);
        assert!(plan.can_uninstall_original());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn applies_plan_to_settings_and_merges_recents() {
        let root = temp_dir("apply");
        let (paths, _data, user) = make_fake_arduino_setup(&root, false);
        let plan = discover_with(&paths);
        let mut settings = Settings::default();
        settings.recent_sketches = vec![user.join("Blink").to_string_lossy().into_owned()];
        apply_plan_to_settings(&plan, &mut settings);
        assert_eq!(settings.theme, ThemeMode::Light);
        assert_eq!(settings.editor_font_size, 17.0);
        assert_eq!(settings.sketchbook_dir, user.to_string_lossy());
        assert_eq!(settings.additional_urls.len(), 2);
        assert_eq!(settings.serial_baud, 115200);
        assert_eq!(settings.recent_sketches.len(), 2);
        assert!(settings.recent_sketches[0].ends_with("OtherSketch"));
        assert!(settings.last_sketch.ends_with("OtherSketch"));
        assert!(!settings.import_prompt_done);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn ide1_preferences_parse_and_do_not_override_ide2_values() {
        let mut prefs = ImportedPrefs::default();
        parse_ide1_prefs(
            "# comment\n[preferences]\nsketchbook.path=C:\\Arduino\nboard=arduino:avr:nano\nserial.port=COM7\nupload.using=arduinoasisp\nupload.verify=true\nbuild.verbose=true\ncompiler.warning.level=more\neditor.font.size=16\nboard_manager.additional_urls=https://a/b.json,https://c/d.json\n",
            &mut prefs,
        );
        assert_eq!(prefs.sketchbook_dir.as_deref(), Some("C:\\Arduino"));
        assert_eq!(prefs.last_fqbn.as_deref(), Some("arduino:avr:nano"));
        assert_eq!(prefs.last_board_name.as_deref(), Some("nano"));
        assert_eq!(prefs.last_port.as_deref(), Some("COM7"));
        assert_eq!(prefs.last_programmer.as_deref(), Some("arduinoasisp"));
        assert_eq!(prefs.upload_verify, Some(true));
        assert_eq!(prefs.compile_verbose, Some(true));
        assert_eq!(prefs.compile_warnings.as_deref(), Some("More"));
        assert_eq!(prefs.editor_font_size, Some(16.0));
        assert_eq!(
            prefs.additional_urls,
            Some(vec![
                "https://a/b.json".to_owned(),
                "https://c/d.json".to_owned()
            ])
        );
        // Existing (IDE 2.x) values win.
        prefs.last_fqbn = Some("arduino:avr:uno".to_owned());
        parse_ide1_prefs("board=arduino:avr:mega\nupload.using=default\n", &mut prefs);
        assert_eq!(prefs.last_fqbn.as_deref(), Some("arduino:avr:uno"));
    }

    #[test]
    fn jsonc_parser_handles_comments_and_trailing_commas() {
        let v = parse_jsonc(
            r#"{
              // line comment
              "a": 1, /* block
              comment */
              "url": "https://example.com//not-a-comment",
              "arr": [1, 2,],
            }"#,
        )
        .unwrap();
        assert_eq!(v["a"], 1);
        assert_eq!(v["url"], "https://example.com//not-a-comment");
        assert_eq!(v["arr"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn cli_yaml_parser_and_command_line_splitter() {
        let y = parse_cli_yaml(
            "board_manager:\n  additional_urls:\n    - https://x/y.json\ndirectories:\n  data: C:\\data\n  user: C:\\user\n  builtin:\n    libraries: C:\\builtin\nlocale: en\n",
        );
        assert_eq!(y.additional_urls, vec!["https://x/y.json".to_owned()]);
        assert_eq!(y.data_dir.as_deref(), Some("C:\\data"));
        assert_eq!(y.user_dir.as_deref(), Some("C:\\user"));
        assert_eq!(y.builtin_libraries.as_deref(), Some("C:\\builtin"));

        let (prog, args) = split_command_line(
            "\"C:\\Program Files\\Arduino IDE\\Uninstall Arduino IDE.exe\" /S /quiet",
        );
        assert_eq!(
            prog,
            "C:\\Program Files\\Arduino IDE\\Uninstall Arduino IDE.exe"
        );
        assert_eq!(args, vec!["/S", "/quiet"]);
        let (prog, args) = split_command_line("C:\\tools\\uninst.exe /S");
        assert_eq!(prog, "C:\\tools\\uninst.exe");
        assert_eq!(args, vec!["/S"]);
    }

    #[test]
    fn file_uri_and_recent_parsing() {
        assert_eq!(
            file_uri_to_path("file:///d%3A/My%20Sketches/Blink"),
            Some(PathBuf::from(if cfg!(windows) {
                "d:\\My Sketches\\Blink"
            } else {
                "/d:/My Sketches/Blink"
            }))
        );
        assert_eq!(
            file_uri_to_path("C:\\plain\\path"),
            Some(PathBuf::from("C:\\plain\\path"))
        );
        assert_eq!(file_uri_to_path(""), None);
        assert_eq!(percent_decode("a%20b%2"), "a b%2");
    }

    #[test]
    fn uninstall_portable_removes_only_app_folder_and_keeps_user_data() {
        let root = temp_dir("uninstall");
        let (paths, data, user) = make_fake_arduino_setup(&root, true);
        let plan = discover_with(&paths);
        let install = plan.original_install.clone().unwrap();
        let app_dir = install.install_location.clone().unwrap();
        let msg = uninstall_original_ide(&install, false).unwrap();
        assert!(msg.contains("sketchbook"));
        assert!(!app_dir.exists());
        assert!(user.join("libraries").join("Servo").is_dir());
        assert!(user.join("Blink").join("Blink.ino").is_file());
        assert!(data
            .join("packages/arduino/hardware/avr/1.8.8/platform.txt")
            .is_file());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn uninstall_refuses_to_remove_non_arduino_folders() {
        let root = temp_dir("unsafe");
        let random = root.join("ImportantStuff");
        fs::create_dir_all(&random).unwrap();
        fs::write(random.join("file.txt"), "keep me").unwrap();
        let fake = OriginalIdeInstall {
            display_name: "Arduino IDE".to_owned(),
            version: "portable".to_owned(),
            install_location: Some(random.clone()),
            portable: true,
            ..Default::default()
        };
        assert!(uninstall_original_ide(&fake, false).is_err());
        assert!(random.join("file.txt").is_file());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn sync_cli_config_writes_imported_directories() {
        let root = temp_dir("sync");
        let cfg = root.join("arduino-cli.yaml");
        let settings = Settings {
            sketchbook_dir: root.join("user").to_string_lossy().into_owned(),
            cli_data_dir: root.join("data").to_string_lossy().into_owned(),
            cli_builtin_libraries_dir: root.join("builtin").to_string_lossy().into_owned(),
            additional_urls: vec!["https://example.com/package_index.json".to_owned()],
            ..Default::default()
        };
        sync_cli_config(&settings, &cfg).unwrap();
        let v: serde_yaml::Value =
            serde_yaml::from_str(&fs::read_to_string(&cfg).unwrap()).unwrap();
        assert_eq!(
            yaml_nonempty_string(&v, &["directories", "data"]).unwrap(),
            root.join("data").to_string_lossy()
        );
        assert_eq!(
            yaml_nonempty_string(&v, &["directories", "user"]).unwrap(),
            root.join("user").to_string_lossy()
        );
        assert_eq!(
            yaml_nonempty_string(&v, &["directories", "builtin", "libraries"]).unwrap(),
            root.join("builtin").to_string_lossy()
        );
        assert_eq!(
            v["board_manager"]["additional_urls"][0].as_str(),
            Some("https://example.com/package_index.json")
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn no_original_setup_means_nothing_to_import() {
        let root = temp_dir("empty");
        let paths = SearchPaths {
            home: root.join("home"),
            appdata: None,
            local_appdata: None,
            program_files: None,
            ide_config_dirs: vec![root.join("nonexistent")],
            original_install_override: None,
            detect_registry: false,
        };
        fs::create_dir_all(&paths.home).unwrap();
        let plan = discover_with(&paths);
        assert!(!plan.has_original_setup);
        assert!(!plan.has_any_data());
        assert!(plan.original_install.is_none());
        let _ = fs::remove_dir_all(root);
    }
}
