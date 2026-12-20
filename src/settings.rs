//! Persistent application preferences (`settings.json`).

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    Light,
    Dark,
    #[default]
    System,
}

impl ThemeMode {
    pub fn label(self) -> &'static str {
        match self {
            ThemeMode::Light => "Light",
            ThemeMode::Dark => "Dark",
            ThemeMode::System => "System",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub theme: ThemeMode,
    pub sketchbook_dir: String,
    pub cli_path: String,
    /// Arduino CLI configuration file managed by the IDE. Empty = auto.
    pub cli_config_file: String,
    /// Arduino CLI data directory (`directories.data`). Empty = CLI default.
    /// Imported from an existing Arduino setup so installed cores are reused.
    pub cli_data_dir: String,
    /// Arduino CLI built-in libraries directory (`directories.builtin.libraries`).
    pub cli_builtin_libraries_dir: String,
    /// True once the first-run import wizard has been shown or skipped.
    pub import_prompt_done: bool,
    pub compile_verbose: bool,
    pub compile_warnings: String,
    pub upload_verbose: bool,
    pub upload_verify: bool,
    pub upload_auto_verify: bool,
    pub sketchbook_show_all_files: bool,
    pub interface_scale: f32,
    pub editor_font_size: f32,
    pub line_numbers: bool,
    pub auto_save_before_verify: bool,
    pub serial_baud: u32,
    pub serial_line_ending: String,
    pub serial_autoscroll: bool,
    pub serial_timestamp: bool,
    pub plotter_baud: u32,
    pub plotter_samples: usize,
    pub recent_sketches: Vec<String>,
    pub last_sketch: String,
    pub last_fqbn: String,
    pub last_port: String,
    pub last_board_name: String,
    pub last_board_options: std::collections::BTreeMap<String, String>,
    pub last_programmer: String,
    pub window_width: f32,
    pub window_height: f32,
    pub additional_urls: Vec<String>,
    pub check_for_updates: bool,
    pub show_sidebar: bool,
    pub sidebar_width: f32,
    pub bottom_panel_height: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: ThemeMode::Dark,
            sketchbook_dir: default_sketchbook_dir().to_string_lossy().into_owned(),
            cli_path: String::new(),
            cli_config_file: String::new(),
            cli_data_dir: String::new(),
            cli_builtin_libraries_dir: String::new(),
            import_prompt_done: false,
            compile_verbose: false,
            compile_warnings: "None".to_owned(),
            upload_verbose: false,
            upload_verify: false,
            upload_auto_verify: true,
            sketchbook_show_all_files: false,
            interface_scale: 100.0,
            editor_font_size: 14.0,
            line_numbers: true,
            auto_save_before_verify: true,
            serial_baud: 9600,
            serial_line_ending: "New Line".to_owned(),
            serial_autoscroll: true,
            serial_timestamp: false,
            plotter_baud: 9600,
            plotter_samples: 500,
            recent_sketches: Vec::new(),
            last_sketch: String::new(),
            last_fqbn: String::new(),
            last_port: String::new(),
            last_board_name: String::new(),
            last_board_options: Default::default(),
            last_programmer: String::new(),
            window_width: 1360.0,
            window_height: 860.0,
            additional_urls: Vec::new(),
            check_for_updates: true,
            show_sidebar: true,
            sidebar_width: 320.0,
            bottom_panel_height: 230.0,
        }
    }
}

impl Settings {
    pub fn sketchbook_path(&self) -> PathBuf {
        if self.sketchbook_dir.trim().is_empty() {
            default_sketchbook_dir()
        } else {
            PathBuf::from(self.sketchbook_dir.trim())
        }
    }

    /// Imported Arduino CLI data directory (`directories.data`), if any.
    pub fn cli_data_path(&self) -> Option<PathBuf> {
        let v = self.cli_data_dir.trim();
        if v.is_empty() {
            None
        } else {
            Some(PathBuf::from(v))
        }
    }

    /// Imported built-in libraries directory (`directories.builtin.libraries`).
    pub fn cli_builtin_libraries_path(&self) -> Option<PathBuf> {
        let v = self.cli_builtin_libraries_dir.trim();
        if v.is_empty() {
            None
        } else {
            Some(PathBuf::from(v))
        }
    }

    pub fn load(path: &Path) -> Self {
        match fs::read_to_string(path) {
            Ok(text) => serde_json::from_str::<Settings>(&text).unwrap_or_default(),
            Err(_) => Self::default(),
        }
    }

    /// Loads and sanitises values that would otherwise break the UI.
    pub fn load_or_default(path: &Path) -> Self {
        let mut s = Self::load(path);
        s.interface_scale = s.interface_scale.clamp(75.0, 200.0);
        s.editor_font_size = s.editor_font_size.clamp(9.0, 36.0);
        s.plotter_samples = s.plotter_samples.clamp(50, 5000);
        s.sidebar_width = s.sidebar_width.clamp(220.0, 640.0);
        s.bottom_panel_height = s.bottom_panel_height.clamp(120.0, 600.0);
        if s.sketchbook_dir.trim().is_empty() {
            s.sketchbook_dir = default_sketchbook_dir().to_string_lossy().into_owned();
        }
        s
    }

    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        // Write atomically: temp file + rename, so a crash never corrupts settings.
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, json)?;
        fs::rename(&tmp, path)
    }

    pub fn add_recent(&mut self, path: &Path) {
        let s = path.to_string_lossy().into_owned();
        self.recent_sketches
            .retain(|p| !paths_equal(Path::new(p), path));
        self.recent_sketches.insert(0, s);
        self.recent_sketches.truncate(15);
    }
}

pub fn paths_equal(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => {
            let norm = |p: &Path| p.to_string_lossy().replace('\\', "/").to_lowercase();
            norm(a) == norm(b)
        }
    }
}

pub fn default_sketchbook_dir() -> PathBuf {
    let home = directories::UserDirs::new().map(|d| d.home_dir().to_path_buf());
    match home {
        Some(home) => home.join("Documents").join("Arduino"),
        None => PathBuf::from("Arduino"),
    }
}

/// Root directory holding settings, CLI config and build artifacts.
/// Override with `ARDUINO_RIDE_CONFIG_DIR` (used by portable installs/tests).
pub fn config_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("ARDUINO_RIDE_CONFIG_DIR") {
        if !dir.trim().is_empty() {
            return PathBuf::from(dir);
        }
    }
    if let Some(dirs) = directories::ProjectDirs::from("cc", "arduino", "ArduinoRide") {
        dirs.config_dir().to_path_buf()
    } else {
        PathBuf::from(".arduino-ride")
    }
}

/// Root directory for temporary unsaved sketches.
pub fn unsaved_sketch_root() -> PathBuf {
    std::env::temp_dir().join("arduino-ride-unsaved")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "arduino-ride-settings-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn defaults_match_ide_expectations() {
        let s = Settings::default();
        assert!(s.upload_auto_verify);
        assert_eq!(s.serial_baud, 9600);
        assert_eq!(s.compile_warnings, "None");
        assert_eq!(s.editor_font_size, 14.0);
        assert_eq!(s.serial_line_ending, "New Line");
    }

    #[test]
    fn roundtrip_through_disk() {
        let dir = temp_dir("roundtrip");
        let path = dir.join("settings.json");
        let mut s = Settings::default();
        s.theme = ThemeMode::Light;
        s.serial_baud = 115200;
        s.compile_verbose = true;
        s.editor_font_size = 18.0;
        s.add_recent(Path::new("/tmp/one"));
        s.save_to(&path).unwrap();
        let loaded = Settings::load_or_default(&path);
        assert_eq!(loaded.theme, ThemeMode::Light);
        assert_eq!(loaded.serial_baud, 115200);
        assert!(loaded.compile_verbose);
        assert_eq!(loaded.editor_font_size, 18.0);
        assert_eq!(loaded.recent_sketches, vec!["/tmp/one".to_string()]);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn corrupt_settings_fall_back_to_defaults() {
        let dir = temp_dir("corrupt");
        let path = dir.join("settings.json");
        fs::write(&path, "{not json").unwrap();
        let loaded = Settings::load_or_default(&path);
        assert_eq!(loaded, Settings::default());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn out_of_range_values_are_clamped() {
        let dir = temp_dir("clamp");
        let path = dir.join("settings.json");
        fs::write(
            &path,
            r#"{"editor_font_size": 2.0, "interface_scale": 900.0, "plotter_samples": 1, "sidebar_width": 10.0}"#,
        )
        .unwrap();
        let loaded = Settings::load_or_default(&path);
        assert_eq!(loaded.editor_font_size, 9.0);
        assert_eq!(loaded.interface_scale, 200.0);
        assert_eq!(loaded.plotter_samples, 50);
        assert_eq!(loaded.sidebar_width, 220.0);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn recent_is_deduplicated_and_bounded() {
        let mut s = Settings::default();
        for i in 0..20 {
            s.add_recent(Path::new(&format!("/tmp/s{i}")));
        }
        assert_eq!(s.recent_sketches.len(), 15);
        s.add_recent(Path::new("/tmp/s10"));
        assert_eq!(s.recent_sketches[0], "/tmp/s10");
        assert_eq!(
            s.recent_sketches
                .iter()
                .filter(|p| *p == "/tmp/s10")
                .count(),
            1
        );
    }
}
