//! Domain types shared by the backend and the GUI.

use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::fmt;
use std::path::PathBuf;

/// A board known to the installed platforms (from `board listall`).
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Board {
    pub name: String,
    pub fqbn: String,
    #[serde(default)]
    pub platform_id: String,
    #[serde(default)]
    pub platform_name: String,
    #[serde(default)]
    pub platform_version: String,
}

impl Board {
    pub fn display(&self) -> String {
        format!("{} ({})", self.name, self.fqbn)
    }
}

/// A serial/network port reported by `arduino-cli board list`.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Port {
    pub address: String,
    pub label: String,
    pub protocol: String,
    pub protocol_label: String,
    #[serde(default)]
    pub board_name: Option<String>,
    #[serde(default)]
    pub fqbn: Option<String>,
}

impl Port {
    pub fn display(&self) -> String {
        format!("{} ({})", self.address, self.protocol_label)
    }
}

/// Selected board + port + board options, as persisted between sessions.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct BoardsConfig {
    #[serde(default)]
    pub board: Option<Board>,
    #[serde(default)]
    pub port: Option<Port>,
    /// Board configuration options, e.g. `cpu -> atmega328old`.
    #[serde(default)]
    pub options: BTreeMap<String, String>,
}

impl BoardsConfig {
    pub fn fqbn(&self) -> Option<&str> {
        self.board.as_ref().map(|b| b.fqbn.as_str())
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct BoardOptionValue {
    pub value: String,
    pub label: String,
    pub selected: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct BoardOption {
    pub option: String,
    pub label: String,
    pub values: Vec<BoardOptionValue>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct BoardDetails {
    pub name: String,
    pub fqbn: String,
    pub version: String,
    pub options: Vec<BoardOption>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct BoardRelease {
    pub name: String,
    pub version: String,
    pub installed: bool,
    pub compatible: bool,
    #[serde(default)]
    pub boards: Vec<String>,
    #[serde(default)]
    pub help_url: Option<String>,
    #[serde(default)]
    pub types: Vec<String>,
}

/// An installable core ("platform") from `core list` / `core search`.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct CorePlatform {
    pub id: String,
    pub name: String,
    pub maintainer: String,
    pub website: String,
    pub email: String,
    pub installed_version: Option<String>,
    pub latest_version: Option<String>,
    #[serde(default)]
    pub available_versions: Vec<String>,
    #[serde(default)]
    pub boards: Vec<String>,
    #[serde(default)]
    pub types: Vec<String>,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub releases: Vec<BoardRelease>,
}

impl CorePlatform {
    pub fn is_installed(&self) -> bool {
        self.installed_version.is_some()
    }

    pub fn has_update(&self) -> bool {
        match (&self.installed_version, &self.latest_version) {
            (Some(installed), Some(latest)) => {
                compare_versions(latest, installed) == Ordering::Greater
            }
            _ => false,
        }
    }
}

/// A library from `lib search` or `lib list`.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Library {
    pub name: String,
    pub author: String,
    pub maintainer: String,
    pub sentence: String,
    pub paragraph: String,
    pub website: String,
    pub category: String,
    #[serde(default)]
    pub architectures: Vec<String>,
    #[serde(default)]
    pub types: Vec<String>,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub installed_version: Option<String>,
    #[serde(default)]
    pub available_versions: Vec<String>,
    #[serde(default)]
    pub latest_version: Option<String>,
    #[serde(default)]
    pub install_dir: Option<PathBuf>,
    #[serde(default)]
    pub provides_includes: Vec<String>,
}

impl Library {
    pub fn has_update(&self) -> bool {
        match (&self.installed_version, &self.latest_version) {
            (Some(installed), Some(latest)) => {
                compare_versions(latest, installed) == Ordering::Greater
            }
            _ => false,
        }
    }

    pub fn include_header(&self) -> String {
        self.provides_includes
            .first()
            .cloned()
            .unwrap_or_else(|| format!("{}.h", self.name.replace(' ', "_")))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
    Info,
}

impl fmt::Display for Severity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Severity::Error => f.write_str("error"),
            Severity::Warning => f.write_str("warning"),
            Severity::Info => f.write_str("info"),
        }
    }
}

impl Default for Severity {
    fn default() -> Self {
        Severity::Info
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Diagnostic {
    pub severity: Severity,
    pub message: String,
    #[serde(default)]
    pub file: Option<PathBuf>,
    #[serde(default)]
    pub line: Option<u32>,
    #[serde(default)]
    pub column: Option<u32>,
}

impl Diagnostic {
    pub fn location_label(&self) -> String {
        let file = self
            .file
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        match (file.is_empty(), self.line, self.column) {
            (false, Some(l), Some(c)) => format!("{file}:{l}:{c}"),
            (false, Some(l), None) => format!("{file}:{l}"),
            (false, _, _) => file,
            (true, Some(l), _) => format!("line {l}"),
            _ => String::new(),
        }
    }

    /// First line of the message, used for inline markers and compact lists.
    pub fn title(&self) -> &str {
        self.message.lines().next().unwrap_or("").trim()
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct MemoryUsage {
    pub name: String,
    pub size: u64,
    pub max_size: u64,
}

impl MemoryUsage {
    pub fn percent(&self) -> f32 {
        if self.max_size == 0 {
            0.0
        } else {
            (self.size as f32 / self.max_size as f32) * 100.0
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CompileOutcome {
    pub success: bool,
    pub compiler_out: String,
    pub compiler_err: String,
    pub error: Option<String>,
    pub build_path: Option<PathBuf>,
    pub diagnostics: Vec<Diagnostic>,
    pub memory: Vec<MemoryUsage>,
    pub raw_stdout: String,
    pub raw_stderr: String,
}

impl CompileOutcome {
    /// Complete textual log as shown in the Output panel.
    pub fn log_text(&self) -> String {
        let mut out = String::new();
        if !self.compiler_out.trim().is_empty() {
            out.push_str(self.compiler_out.trim_end());
            out.push('\n');
        }
        if !self.compiler_err.trim().is_empty() {
            out.push_str(self.compiler_err.trim_end());
            out.push('\n');
        }
        if out.trim().is_empty() {
            if !self.raw_stderr.trim().is_empty() {
                out.push_str(self.raw_stderr.trim_end());
                out.push('\n');
            } else if let Some(err) = &self.error {
                out.push_str(err);
                out.push('\n');
            } else if self.raw_stdout.trim().starts_with('{') {
                out.push_str(self.raw_stdout.trim());
                out.push('\n');
            }
        }
        out
    }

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

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct UploadOutcome {
    pub success: bool,
    pub stdout: String,
    pub stderr: String,
    pub error: Option<String>,
}

impl UploadOutcome {
    pub fn log_text(&self) -> String {
        let mut out = String::new();
        if !self.stdout.trim().is_empty() {
            out.push_str(self.stdout.trim_end());
            out.push('\n');
        }
        if let Some(err) = &self.error {
            if !err.trim().is_empty() {
                out.push_str(err.trim_end());
                out.push('\n');
            }
        }
        if !self.stderr.trim().is_empty() {
            out.push_str(self.stderr.trim_end());
            out.push('\n');
        }
        out
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CompileOptions {
    pub sketch_dir: PathBuf,
    pub fqbn: Option<String>,
    pub board_options: BTreeMap<String, String>,
    pub build_path: PathBuf,
    pub verbose: bool,
    pub clean: bool,
    pub export_binaries: bool,
    pub warnings: String,
    pub port: Option<String>,
    pub programmer: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct UploadOptions {
    pub sketch_dir: PathBuf,
    pub fqbn: Option<String>,
    pub board_options: BTreeMap<String, String>,
    pub build_path: PathBuf,
    pub port: Option<String>,
    pub verbose: bool,
    pub verify: bool,
    pub programmer: Option<String>,
}

/// One source file loaded in an editor tab.
///
/// Undo/redo history lives in egui's per-widget `TextEditState` (keyed by the
/// file path), so switching tabs preserves each file's edit history.
#[derive(Clone, Debug)]
pub struct OpenFile {
    pub path: PathBuf,
    pub content: String,
    pub saved_content: String,
    /// Last known caret position, shown in the status bar.
    pub cursor_line: usize,
    pub cursor_col: usize,
    /// Pending "go to line/column" request (1-based) triggered by a compiler
    /// error, a search hit or a problem list click.
    pub goto_line: Option<usize>,
    pub goto_col: Option<usize>,
    /// Byte range to select when jumping to a search match.
    pub goto_range: Option<(usize, usize)>,
}

impl OpenFile {
    pub fn new(path: PathBuf, content: String) -> Self {
        Self {
            path,
            saved_content: content.clone(),
            content,
            cursor_line: 1,
            cursor_col: 1,
            goto_line: None,
            goto_col: None,
            goto_range: None,
        }
    }

    pub fn is_dirty(&self) -> bool {
        self.content != self.saved_content
    }

    pub fn file_name(&self) -> String {
        self.path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Untitled".to_owned())
    }

    pub fn line_count(&self) -> usize {
        self.content.lines().count().max(1)
    }
}

/// Compare two version strings using a semver-like natural ordering.
/// Handles prefixes (`v1.2.3`), build metadata and pre-release tags
/// (`1.0.0-beta.1` < `1.0.0`).
pub fn compare_versions(a: &str, b: &str) -> Ordering {
    fn parse(v: &str) -> (Vec<u64>, Vec<String>) {
        let v = v.trim().trim_start_matches('v');
        // Strip build metadata.
        let v = v.split('+').next().unwrap_or(v);
        let (core, pre) = match v.split_once('-') {
            Some((c, p)) => (c, Some(p)),
            None => (v, None),
        };
        let core_nums: Vec<u64> = core
            .split('.')
            .map(|part| {
                let digits: String = part.chars().take_while(|c| c.is_ascii_digit()).collect();
                digits.parse().unwrap_or(0)
            })
            .collect();
        let pre_parts = pre
            .map(|p| p.split('.').map(|s| s.to_ascii_lowercase()).collect())
            .unwrap_or_default();
        (core_nums, pre_parts)
    }

    let (a_core, a_pre) = parse(a);
    let (b_core, b_pre) = parse(b);
    let len = a_core.len().max(b_core.len());
    for i in 0..len {
        let av = a_core.get(i).copied().unwrap_or(0);
        let bv = b_core.get(i).copied().unwrap_or(0);
        match av.cmp(&bv) {
            Ordering::Equal => {}
            other => return other,
        }
    }
    // A version without pre-release is greater than one with it.
    match (a_pre.is_empty(), b_pre.is_empty()) {
        (true, true) => Ordering::Equal,
        (true, false) => Ordering::Greater,
        (false, true) => Ordering::Less,
        (false, false) => {
            for (ap, bp) in a_pre.iter().zip(b_pre.iter()) {
                let an = ap.parse::<u64>();
                let bn = bp.parse::<u64>();
                let ord = match (an, bn) {
                    (Ok(x), Ok(y)) => x.cmp(&y),
                    (Ok(_), Err(_)) => Ordering::Less, // numeric identifiers < alphanumeric
                    (Err(_), Ok(_)) => Ordering::Greater,
                    (Err(_), Err(_)) => ap.cmp(bp),
                };
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            a_pre.len().cmp(&b_pre.len())
        }
    }
}

/// Best (highest) version from an iterator of version strings.
pub fn latest_version<'a, I: IntoIterator<Item = &'a str>>(versions: I) -> Option<String> {
    versions
        .into_iter()
        .max_by(|a, b| compare_versions(a, b))
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_ordering() {
        assert_eq!(compare_versions("1.8.8", "1.8.7"), Ordering::Greater);
        assert_eq!(compare_versions("1.10.0", "1.9.9"), Ordering::Greater);
        assert_eq!(compare_versions("2.0", "2.0.0"), Ordering::Equal);
        assert_eq!(compare_versions("1.0.0-beta.1", "1.0.0"), Ordering::Less);
        assert_eq!(
            compare_versions("1.0.0-beta.2", "1.0.0-beta.10"),
            Ordering::Less
        );
        assert_eq!(
            compare_versions("1.0.0-rc.1", "1.0.0-beta.9"),
            Ordering::Greater
        );
        assert_eq!(compare_versions("v3.1.2", "3.1.2"), Ordering::Equal);
        assert_eq!(
            compare_versions("1.0.0+build5", "1.0.0+build9"),
            Ordering::Equal
        );
    }

    #[test]
    fn latest_version_picks_max() {
        let v = latest_version(["1.0.0", "1.3.0", "1.2.5", "1.10.0"]);
        assert_eq!(v.as_deref(), Some("1.10.0"));
        assert_eq!(latest_version(Vec::<&str>::new()), None);
    }

    #[test]
    fn open_file_tracks_dirty_state_from_saved_snapshot() {
        let mut f = OpenFile::new(PathBuf::from("a.ino"), "one".into());
        assert!(!f.is_dirty());
        f.content = "one two".into();
        assert!(f.is_dirty());
        f.saved_content = f.content.clone();
        assert!(!f.is_dirty());
        assert_eq!(f.file_name(), "a.ino");
        assert_eq!(f.line_count(), 1);
    }
}
