//! Thin, typed wrapper around the `arduino-cli` binary.
//!
//! The real Arduino IDE 2.x talks to an `arduino-cli` daemon over gRPC. We
//! deliberately invoke the same CLI in one-shot mode instead: fewer moving
//! parts, identical toolchains, and every operation maps to a command users
//! can reproduce in a terminal.

use crate::model::*;
use regex::Regex;
use serde_json::Value;
use std::collections::HashSet;
use std::ffi::OsString;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::OnceLock;

#[derive(Debug)]
pub enum CliError {
    NotFound(PathBuf),
    Io { command: String, source: io::Error },
    Failed { command: String, message: String },
    Parse { command: String, message: String },
}

impl fmt::Display for CliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CliError::NotFound(p) => write!(
                f,
                "arduino-cli was not found (looked for {}). Install Arduino CLI 1.6+ or set its path in Preferences.",
                p.display()
            ),
            CliError::Io { command, source } => write!(f, "Failed to run `{command}`: {source}"),
            CliError::Failed { command, message } => {
                write!(f, "`{command}` failed: {message}")
            }
            CliError::Parse { command, message } => {
                write!(f, "Could not parse output of `{command}`: {message}")
            }
        }
    }
}

impl std::error::Error for CliError {}

#[derive(Clone, Debug, Default)]
pub struct TextOutput {
    pub success: bool,
    pub stdout: String,
    pub stderr: String,
}

impl TextOutput {
    pub fn log_text(&self) -> String {
        let mut out = String::new();
        if !self.stdout.trim().is_empty() {
            out.push_str(self.stdout.trim_end());
            out.push('\n');
        }
        if !self.stderr.trim().is_empty() {
            out.push_str(self.stderr.trim_end());
            out.push('\n');
        }
        out
    }
}

#[derive(Clone, Debug, Default)]
pub struct CliConfigDump {
    pub data_dir: PathBuf,
    pub user_dir: PathBuf,
    pub additional_urls: Vec<String>,
}

/// Location and global options for invoking `arduino-cli`.
#[derive(Clone, Debug)]
pub struct Cli {
    path: PathBuf,
    config_file: Option<PathBuf>,
    config_dir: Option<PathBuf>,
    env: Vec<(String, String)>,
}

impl Cli {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            config_file: None,
            config_dir: None,
            env: Vec::new(),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Use a specific CLI YAML config file (`--config-file`).
    pub fn with_config_file(mut self, file: Option<PathBuf>) -> Self {
        self.config_file = file;
        self
    }

    /// Use a CLI config directory (`--config-dir`).
    pub fn with_config_dir(mut self, dir: Option<PathBuf>) -> Self {
        self.config_dir = dir;
        self
    }

    /// Extra environment variable for child processes.
    pub fn with_env(mut self, key: &str, value: impl Into<String>) -> Self {
        self.env.push((key.to_owned(), value.into()));
        self
    }

    /// Isolate CLI data/sketchbook directories through the documented
    /// `ARDUINO_DIRECTORIES_*` environment variables.
    pub fn with_directories(mut self, data_dir: &Path, user_dir: &Path) -> Self {
        self.env.push((
            "ARDUINO_DIRECTORIES_DATA".to_owned(),
            data_dir.to_string_lossy().into_owned(),
        ));
        self.env.push((
            "ARDUINO_DIRECTORIES_USER".to_owned(),
            user_dir.to_string_lossy().into_owned(),
        ));
        self
    }

    fn global_args(&self, json: bool) -> Vec<OsString> {
        let mut args: Vec<OsString> = Vec::new();
        args.push("--no-color".into());
        if json {
            args.push("--json".into());
        }
        if let Some(file) = &self.config_file {
            args.push("--config-file".into());
            args.push(file.clone().into_os_string());
        } else if let Some(dir) = &self.config_dir {
            args.push("--config-dir".into());
            args.push(dir.clone().into_os_string());
        }
        args
    }

    fn command_with(&self, json: bool, args: &[OsString]) -> Command {
        let mut cmd = Command::new(&self.path);
        cmd.args(self.global_args(json));
        cmd.args(args);
        cmd.env("NO_COLOR", "1");
        for (k, v) in &self.env {
            cmd.env(k, v);
        }
        cmd.stdin(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        cmd
    }

    fn run_raw(&self, json: bool, args: &[OsString]) -> Result<Output, CliError> {
        let display = self.describe(args);
        self.command_with(json, args).output().map_err(|source| {
            if source.kind() == io::ErrorKind::NotFound {
                // Distinguish "cli missing" from a build tool missing.
                if !self.path.exists() {
                    CliError::NotFound(self.path.clone())
                } else {
                    CliError::Io {
                        command: display,
                        source,
                    }
                }
            } else {
                CliError::Io {
                    command: display,
                    source,
                }
            }
        })
    }

    fn describe(&self, args: &[OsString]) -> String {
        let mut s = self.path.display().to_string();
        for a in args {
            s.push(' ');
            s.push_str(&a.to_string_lossy());
        }
        s
    }

    fn os_args(&self, parts: &[&str]) -> Vec<OsString> {
        parts.iter().map(|p| OsString::from(*p)).collect()
    }

    fn run_json_value(&self, parts: &[&str]) -> Result<Value, CliError> {
        let args = self.os_args(parts);
        let out = self.run_raw(true, &args)?;
        let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
        let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
        if out.status.success() {
            match extract_json(&stdout).or_else(|| extract_json(&stderr)) {
                Some(v) => Ok(v),
                None => Err(CliError::Parse {
                    command: parts.join(" "),
                    message: if stdout.trim().is_empty() {
                        "empty response".to_owned()
                    } else {
                        stdout.chars().take(240).collect()
                    },
                }),
            }
        } else {
            Err(CliError::Failed {
                command: parts.join(" "),
                message: json_error_message(&stdout, &stderr, out.status.code()),
            })
        }
    }

    fn run_text(&self, parts: &[&str]) -> Result<TextOutput, CliError> {
        let args = self.os_args(parts);
        let out = self.run_raw(false, &args)?;
        Ok(TextOutput {
            success: out.status.success(),
            stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        })
    }

    // ------------------------------------------------------------------
    // Version / configuration
    // ------------------------------------------------------------------

    pub fn version(&self) -> Result<String, CliError> {
        let out = self.run_text(&["version"])?;
        parse_version(&out.stdout).ok_or_else(|| CliError::Parse {
            command: "version".to_owned(),
            message: out.stdout.chars().take(120).collect(),
        })
    }

    pub fn config_dump(&self) -> Result<CliConfigDump, CliError> {
        let v = self.run_json_value(&["config", "dump"])?;
        parse_config_dump(&v.to_string()).map_err(|message| CliError::Parse {
            command: "config dump".to_owned(),
            message,
        })
    }

    // ------------------------------------------------------------------
    // Boards manager (cores)
    // ------------------------------------------------------------------

    pub fn core_list(&self) -> Result<Vec<CorePlatform>, CliError> {
        let v = self.run_json_value(&["core", "list"])?;
        parse_core_list(&v.to_string()).map_err(|message| CliError::Parse {
            command: "core list".to_owned(),
            message,
        })
    }

    pub fn core_search(&self, query: &str) -> Result<Vec<CorePlatform>, CliError> {
        let q = query.trim();
        let v = if q.is_empty() {
            self.run_json_value(&["core", "search"])?
        } else {
            self.run_json_value(&["core", "search", q])?
        };
        parse_core_list(&v.to_string()).map_err(|message| CliError::Parse {
            command: "core search".to_owned(),
            message,
        })
    }

    pub fn core_install(&self, id: &str) -> Result<TextOutput, CliError> {
        self.run_text(&["core", "install", id])
    }

    pub fn core_uninstall(&self, id: &str) -> Result<TextOutput, CliError> {
        self.run_text(&["core", "uninstall", id])
    }

    pub fn core_update_index(&self) -> Result<TextOutput, CliError> {
        self.run_text(&["core", "update-index"])
    }

    pub fn lib_update_index(&self) -> Result<TextOutput, CliError> {
        self.run_text(&["lib", "update-index"])
    }

    pub fn update_indexes(&self) -> Result<TextOutput, CliError> {
        self.run_text(&["update-index"])
    }

    // ------------------------------------------------------------------
    // Boards & ports
    // ------------------------------------------------------------------

    pub fn board_list(&self) -> Result<Vec<Port>, CliError> {
        let v = self.run_json_value(&["board", "list"])?;
        parse_board_list(&v.to_string()).map_err(|message| CliError::Parse {
            command: "board list".to_owned(),
            message,
        })
    }

    pub fn board_listall(&self) -> Result<Vec<Board>, CliError> {
        let v = self.run_json_value(&["board", "listall"])?;
        parse_board_listall(&v.to_string()).map_err(|message| CliError::Parse {
            command: "board listall".to_owned(),
            message,
        })
    }

    pub fn board_details(&self, fqbn: &str) -> Result<BoardDetails, CliError> {
        let v = self.run_json_value(&["board", "details", "-b", fqbn])?;
        parse_board_details(&v.to_string()).map_err(|message| CliError::Parse {
            command: format!("board details -b {fqbn}"),
            message,
        })
    }

    // ------------------------------------------------------------------
    // Libraries
    // ------------------------------------------------------------------

    pub fn lib_list(&self) -> Result<Vec<Library>, CliError> {
        let v = self.run_json_value(&["lib", "list"])?;
        parse_lib_list(&v.to_string()).map_err(|message| CliError::Parse {
            command: "lib list".to_owned(),
            message,
        })
    }

    /// Search the library index. The CLI requires a non-empty query; an
    /// empty query returns an empty vector without spawning a process.
    pub fn lib_search(&self, query: &str) -> Result<Vec<Library>, CliError> {
        let q = query.trim();
        if q.is_empty() {
            return Ok(Vec::new());
        }
        let v = self.run_json_value(&["lib", "search", q])?;
        parse_lib_search(&v.to_string()).map_err(|message| CliError::Parse {
            command: "lib search".to_owned(),
            message,
        })
    }

    pub fn lib_install(&self, name: &str, version: Option<&str>) -> Result<TextOutput, CliError> {
        let spec = match version {
            Some(v) if !v.is_empty() => format!("{name}@{v}"),
            _ => name.to_owned(),
        };
        self.run_text(&["lib", "install", &spec])
    }

    pub fn lib_uninstall(&self, name: &str) -> Result<TextOutput, CliError> {
        self.run_text(&["lib", "uninstall", name])
    }

    pub fn lib_install_zip(&self, zip: &Path) -> Result<TextOutput, CliError> {
        let zip = zip.to_string_lossy().into_owned();
        self.run_text(&["lib", "install", "--zip-path", &zip])
    }

    pub fn lib_upgrade(&self, name: &str) -> Result<TextOutput, CliError> {
        self.run_text(&["lib", "upgrade", name])
    }

    // ------------------------------------------------------------------
    // Compile / upload / bootloader / archive
    // ------------------------------------------------------------------

    pub fn compile(&self, opts: &CompileOptions) -> Result<CompileOutcome, CliError> {
        let mut parts: Vec<OsString> = vec!["compile".into()];
        parts.push("--build-path".into());
        parts.push(opts.build_path.clone().into_os_string());
        if let Some(fqbn) = opts.fqbn.as_deref().filter(|s| !s.trim().is_empty()) {
            parts.push("-b".into());
            parts.push(fqbn.into());
        }
        for (k, v) in &opts.board_options {
            parts.push("--board-options".into());
            parts.push(format!("{k}={v}").into());
        }
        if opts.clean {
            parts.push("--clean".into());
        }
        if opts.verbose {
            parts.push("--verbose".into());
        }
        if opts.export_binaries {
            parts.push("--export-binaries".into());
        }
        let warnings = opts.warnings.trim().to_ascii_lowercase();
        if matches!(warnings.as_str(), "none" | "default" | "more" | "all") {
            parts.push("--warnings".into());
            parts.push(warnings.into());
        }
        if let Some(port) = opts.port.as_deref().filter(|s| !s.trim().is_empty()) {
            parts.push("--port".into());
            parts.push(port.into());
        }
        if let Some(programmer) = opts.programmer.as_deref().filter(|s| !s.trim().is_empty()) {
            parts.push("--programmer".into());
            parts.push(programmer.into());
        }
        parts.push(opts.sketch_dir.clone().into_os_string());

        let out = self.run_raw(true, &parts)?;
        let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
        let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
        Ok(parse_compile_output(&stdout, &stderr, out.status.success()))
    }

    pub fn upload(&self, opts: &UploadOptions) -> Result<UploadOutcome, CliError> {
        let mut parts: Vec<OsString> = vec!["upload".into()];
        parts.push("--input-dir".into());
        parts.push(opts.build_path.clone().into_os_string());
        if let Some(fqbn) = opts.fqbn.as_deref().filter(|s| !s.trim().is_empty()) {
            parts.push("-b".into());
            parts.push(fqbn.into());
        }
        if let Some(port) = opts.port.as_deref().filter(|s| !s.trim().is_empty()) {
            parts.push("-p".into());
            parts.push(port.into());
        }
        for (k, v) in &opts.board_options {
            parts.push("--board-options".into());
            parts.push(format!("{k}={v}").into());
        }
        if let Some(programmer) = opts.programmer.as_deref().filter(|s| !s.trim().is_empty()) {
            parts.push("-P".into());
            parts.push(programmer.into());
        }
        if opts.verbose {
            parts.push("--verbose".into());
        }
        if opts.verify {
            parts.push("--verify".into());
        }
        let out = self.run_raw(true, &parts)?;
        let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
        let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
        Ok(parse_upload_output(&stdout, &stderr, out.status.success()))
    }

    pub fn burn_bootloader(
        &self,
        fqbn: &str,
        port: Option<&str>,
        programmer: Option<&str>,
    ) -> Result<TextOutput, CliError> {
        let mut parts: Vec<&str> = vec!["burn-bootloader", "-b", fqbn];
        if let Some(p) = port.filter(|s| !s.is_empty()) {
            parts.push("-p");
            parts.push(p);
        }
        if let Some(p) = programmer.filter(|s| !s.is_empty()) {
            parts.push("-P");
            parts.push(p);
        }
        self.run_text(&parts)
    }

    pub fn archive_sketch(
        &self,
        sketch_dir: &Path,
        archive: &Path,
    ) -> Result<TextOutput, CliError> {
        if archive.exists() {
            let _ = fs::remove_file(archive);
        }
        let sketch = sketch_dir.to_string_lossy().into_owned();
        let archive_s = archive.to_string_lossy().into_owned();
        self.run_text(&["sketch", "archive", &sketch, &archive_s])
    }

    /// Build a command for `arduino-cli monitor` (stdout piped by caller).
    pub fn monitor_command(&self, port: &str, fqbn: Option<&str>, baud: u32) -> Command {
        let mut parts: Vec<OsString> = vec!["monitor".into()];
        parts.push("-p".into());
        parts.push(port.into());
        if let Some(fqbn) = fqbn.filter(|s| !s.trim().is_empty()) {
            parts.push("-b".into());
            parts.push(fqbn.into());
        }
        parts.push("-c".into());
        parts.push(format!("baudrate={baud}").into());
        parts.push("--raw".into());
        let mut cmd = self.command_with(false, &parts);
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        cmd
    }
}

// ----------------------------------------------------------------------
// CLI discovery & config helpers
// ----------------------------------------------------------------------

pub fn exe_name() -> &'static str {
    if cfg!(windows) {
        "arduino-cli.exe"
    } else {
        "arduino-cli"
    }
}

/// Locate `arduino-cli`, mirroring the bundled binary layout of Arduino IDE 2.x
/// and the usual standalone install paths, then falling back to `PATH`.
pub fn locate_cli(preferred: Option<&str>) -> Option<PathBuf> {
    if let Some(p) = preferred.map(str::trim).filter(|p| !p.is_empty()) {
        let path = PathBuf::from(p);
        if path.is_file() {
            return Some(path);
        }
    }
    if let Ok(p) = std::env::var("ARDUINO_CLI_PATH") {
        let path = PathBuf::from(p.trim());
        if path.is_file() {
            return Some(path);
        }
    }

    let exe = exe_name();
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(current) = std::env::current_exe() {
        if let Some(dir) = current.parent() {
            candidates.push(dir.join(exe));
            candidates.push(dir.join("tools").join("arduino-cli").join(exe));
            candidates.push(dir.join("resources").join("arduino-cli").join(exe));
            // Development builds live in target/<profile>; the bundled CLI is in the repo root.
            if let Some(root) = dir.parent().and_then(|p| p.parent()) {
                candidates.push(root.join("tools").join("arduino-cli").join(exe));
            }
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("tools").join("arduino-cli").join(exe));
        candidates.push(cwd.join(exe));
    }

    #[cfg(windows)]
    {
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            candidates.push(
                PathBuf::from(&local)
                    .join("Programs")
                    .join("Arduino IDE")
                    .join("resources")
                    .join("app")
                    .join("lib")
                    .join("backend")
                    .join("resources")
                    .join(exe),
            );
            candidates.push(PathBuf::from(&local).join("Arduino15").join(exe));
        }
        if let Ok(pf) = std::env::var("ProgramFiles") {
            candidates.push(
                PathBuf::from(&pf)
                    .join("Arduino IDE")
                    .join("resources")
                    .join("app")
                    .join("lib")
                    .join("backend")
                    .join("resources")
                    .join(exe),
            );
            candidates.push(PathBuf::from(&pf).join("Arduino CLI").join(exe));
        }
    }
    #[cfg(target_os = "macos")]
    {
        candidates.push(
            PathBuf::from(
                "/Applications/Arduino IDE.app/Contents/Resources/app/lib/backend/resources",
            )
            .join(exe),
        );
        candidates.push(PathBuf::from("/usr/local/bin").join(exe));
        candidates.push(PathBuf::from("/opt/homebrew/bin").join(exe));
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        candidates.push(PathBuf::from("/usr/local/bin").join(exe));
        candidates.push(PathBuf::from("/usr/bin").join(exe));
        candidates.push(PathBuf::from("/opt/arduino-cli").join(exe));
    }

    for c in candidates {
        if c.is_file() {
            return Some(c);
        }
    }

    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join(exe);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

/// Create or update the IDE-managed `arduino-cli.yaml`.
///
/// Only `locale` and `board_manager.additional_urls` are written (plus optional
/// directories for tests); other keys already present are preserved.
pub fn write_cli_config(
    path: &Path,
    data_dir: Option<&Path>,
    user_dir: Option<&Path>,
    additional_urls: &[String],
) -> io::Result<()> {
    write_cli_config_dirs(path, data_dir, user_dir, None, additional_urls)
}

/// Like [`write_cli_config`], and also syncs `directories.builtin.libraries`
/// when imported from an existing Arduino IDE installation.
pub fn write_cli_config_dirs(
    path: &Path,
    data_dir: Option<&Path>,
    user_dir: Option<&Path>,
    builtin_libraries_dir: Option<&Path>,
    additional_urls: &[String],
) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut root = match fs::read_to_string(path) {
        Ok(text) => serde_yaml::from_str::<serde_yaml::Value>(&text)
            .ok()
            .filter(|v| v.is_mapping())
            .unwrap_or_else(|| serde_yaml::Value::Mapping(Default::default())),
        Err(_) => serde_yaml::Value::Mapping(Default::default()),
    };
    let map = root.as_mapping_mut().unwrap();
    map.insert("locale".into(), "en".into());
    let mut bm = serde_yaml::Mapping::new();
    bm.insert(
        "additional_urls".into(),
        serde_yaml::Value::Sequence(
            additional_urls
                .iter()
                .map(|u| serde_yaml::Value::String(u.clone()))
                .collect(),
        ),
    );
    map.insert("board_manager".into(), serde_yaml::Value::Mapping(bm));
    if data_dir.is_some() || user_dir.is_some() || builtin_libraries_dir.is_some() {
        let mut dirs = map
            .get("directories")
            .and_then(|v| v.as_mapping())
            .cloned()
            .unwrap_or_default();
        if let Some(d) = data_dir {
            dirs.insert(
                "data".into(),
                serde_yaml::Value::String(d.to_string_lossy().into_owned()),
            );
        }
        if let Some(d) = user_dir {
            dirs.insert(
                "user".into(),
                serde_yaml::Value::String(d.to_string_lossy().into_owned()),
            );
        }
        if let Some(d) = builtin_libraries_dir {
            let mut builtin = dirs
                .get("builtin")
                .and_then(|v| v.as_mapping())
                .cloned()
                .unwrap_or_default();
            builtin.insert(
                "libraries".into(),
                serde_yaml::Value::String(d.to_string_lossy().into_owned()),
            );
            dirs.insert("builtin".into(), serde_yaml::Value::Mapping(builtin));
        }
        map.insert("directories".into(), serde_yaml::Value::Mapping(dirs));
    }
    let text =
        serde_yaml::to_string(&root).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let tmp = path.with_extension("yaml.tmp");
    fs::write(&tmp, text)?;
    fs::rename(&tmp, path)
}

// ----------------------------------------------------------------------
// Pure parsers (unit-tested against real arduino-cli 1.6 output)
// ----------------------------------------------------------------------

fn strip_ansi(s: &str) -> String {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"\x1b\[[0-9;?]*[ -/]*[@-~]").unwrap());
    re.replace_all(s, "").into_owned()
}

fn extract_json(text: &str) -> Option<Value> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
        return Some(v);
    }
    let start = trimmed.find('{')?;
    let end = trimmed.rfind('}')?;
    if end <= start {
        return None;
    }
    serde_json::from_str::<Value>(&trimmed[start..=end]).ok()
}

fn json_error_message(stdout: &str, stderr: &str, code: Option<i32>) -> String {
    for text in [stderr, stdout] {
        if let Some(v) = extract_json(text) {
            if let Some(err) = v.get("error").and_then(Value::as_str) {
                // Upload failures nest the useful compiler/uploader output.
                let nested = v
                    .get("output")
                    .and_then(|o| o.get("stderr"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim();
                if nested.is_empty() {
                    return err.trim().to_owned();
                }
                return format!("{}\n{}", err.trim(), nested);
            }
            if let Some(msg) = v.get("message").and_then(Value::as_str) {
                return msg.trim().to_owned();
            }
        }
    }
    let err = strip_ansi(stderr).trim().to_owned();
    if !err.is_empty() {
        return err;
    }
    match code {
        Some(c) => format!("exit code {c}"),
        None => "process terminated".to_owned(),
    }
}

pub fn parse_version(text: &str) -> Option<String> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"Version:\s*([^\s]+)").unwrap());
    if let Some(caps) = re.captures(text) {
        return Some(caps[1].trim().to_owned());
    }
    text.lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(|l| l.to_owned())
}

fn vstr(v: &Value, key: &str) -> String {
    v.get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_owned()
}

fn opt_string(v: &Value, key: &str) -> Option<String> {
    v.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

pub fn parse_config_dump(text: &str) -> Result<CliConfigDump, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let cfg = v.get("config").unwrap_or(&v);
    let dirs = cfg.get("directories");
    let strings = |val: Option<&Value>| -> Vec<String> {
        val.and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default()
    };
    Ok(CliConfigDump {
        data_dir: dirs
            .and_then(|d| d.get("data"))
            .and_then(Value::as_str)
            .map(PathBuf::from)
            .unwrap_or_default(),
        user_dir: dirs
            .and_then(|d| d.get("user"))
            .and_then(Value::as_str)
            .map(PathBuf::from)
            .unwrap_or_default(),
        additional_urls: strings(
            cfg.get("board_manager")
                .and_then(|b| b.get("additional_urls")),
        ),
    })
}

fn clean_text(s: &str) -> String {
    s.replace("<br />", "\n")
        .replace("<br/>", "\n")
        .replace("<br>", "\n")
        .trim()
        .to_owned()
}

pub fn parse_core_list(text: &str) -> Result<Vec<CorePlatform>, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let arr = v
        .get("platforms")
        .and_then(Value::as_array)
        .ok_or_else(|| "missing `platforms` array".to_owned())?;
    let mut result = Vec::with_capacity(arr.len());
    for p in arr {
        let id = vstr(p, "id");
        if id.is_empty() {
            continue;
        }
        let installed_version = opt_string(p, "installed_version");
        let mut releases: Vec<BoardRelease> = Vec::new();
        if let Some(map) = p.get("releases").and_then(Value::as_object) {
            for (key, rel) in map {
                let version = {
                    let s = vstr(rel, "version");
                    if s.is_empty() {
                        key.clone()
                    } else {
                        s
                    }
                };
                let boards = rel
                    .get("boards")
                    .and_then(Value::as_array)
                    .map(|bs| {
                        bs.iter()
                            .filter_map(|b| {
                                b.as_str().map(str::to_owned).or_else(|| {
                                    b.get("name").and_then(Value::as_str).map(str::to_owned)
                                })
                            })
                            .filter(|s| !s.is_empty())
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                let help_url = rel
                    .get("help")
                    .and_then(|h| h.get("online"))
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned);
                let types = rel
                    .get("types")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(Value::as_str)
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default();
                releases.push(BoardRelease {
                    name: vstr(rel, "name"),
                    version: version.clone(),
                    installed: rel
                        .get("installed")
                        .and_then(Value::as_bool)
                        .unwrap_or(false)
                        || installed_version.as_deref() == Some(version.as_str()),
                    compatible: rel
                        .get("compatible")
                        .and_then(Value::as_bool)
                        .unwrap_or(true),
                    boards,
                    help_url,
                    types,
                });
            }
        }
        releases.sort_by(|a, b| compare_versions(&a.version, &b.version));
        let latest_version = opt_string(p, "latest_version").or_else(|| {
            releases
                .iter()
                .filter(|r| r.compatible)
                .map(|r| r.version.clone())
                .max_by(|a, b| compare_versions(a, b))
        });
        let mut available_versions: Vec<String> = releases
            .iter()
            .filter(|r| r.compatible)
            .map(|r| r.version.clone())
            .collect();
        available_versions.sort_by(|a, b| compare_versions(a, b));
        available_versions.dedup();

        let chosen = releases
            .iter()
            .find(|r| Some(&r.version) == latest_version.as_ref() && r.name != "")
            .or_else(|| {
                releases
                    .iter()
                    .find(|r| Some(&r.version) == installed_version.as_ref() && r.name != "")
            })
            .or_else(|| releases.iter().rev().find(|r| !r.name.is_empty()))
            .or_else(|| releases.last());
        let name = chosen
            .map(|r| r.name.clone())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| id.clone());
        let boards = chosen.map(|r| r.boards.clone()).unwrap_or_default();
        let types = chosen.map(|r| r.types.clone()).unwrap_or_default();

        result.push(CorePlatform {
            id,
            name,
            maintainer: vstr(p, "maintainer"),
            website: vstr(p, "website"),
            email: vstr(p, "email"),
            installed_version,
            latest_version,
            available_versions,
            boards,
            types,
            summary: String::new(),
            releases,
        });
    }
    Ok(result)
}

pub fn parse_board_list(text: &str) -> Result<Vec<Port>, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let arr = v
        .get("detected_ports")
        .and_then(Value::as_array)
        .ok_or_else(|| "missing `detected_ports` array".to_owned())?;
    let mut ports = Vec::new();
    for entry in arr {
        let Some(port) = entry.get("port") else {
            continue;
        };
        let address = vstr(port, "address");
        if address.is_empty() {
            continue;
        }
        let label = {
            let l = vstr(port, "label");
            if l.is_empty() {
                address.clone()
            } else {
                l
            }
        };
        let protocol = vstr(port, "protocol");
        let protocol_label = {
            let l = vstr(port, "protocol_label");
            if l.is_empty() {
                "Serial Port".to_owned()
            } else {
                l
            }
        };
        // `matching_boards` may live beside `port` or inside it depending on the CLI version.
        let matching = entry
            .get("matching_boards")
            .or_else(|| port.get("matching_boards"))
            .and_then(Value::as_array);
        let (board_name, fqbn) = match matching.and_then(|m| m.first()) {
            Some(b) => (opt_string(b, "name"), opt_string(b, "fqbn")),
            None => (None, None),
        };
        ports.push(Port {
            address,
            label,
            protocol,
            protocol_label,
            board_name,
            fqbn,
        });
    }
    Ok(ports)
}

pub fn parse_board_listall(text: &str) -> Result<Vec<Board>, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let arr = v
        .get("boards")
        .and_then(Value::as_array)
        .ok_or_else(|| "missing `boards` array".to_owned())?;
    let mut boards = Vec::new();
    for b in arr {
        let fqbn = vstr(b, "fqbn");
        if fqbn.is_empty() {
            continue;
        }
        let platform = b.get("platform");
        let platform_id = platform
            .and_then(|p| p.get("metadata"))
            .map(|m| vstr(m, "id"))
            .unwrap_or_default();
        let release = platform.and_then(|p| p.get("release"));
        let platform_name = release.map(|r| vstr(r, "name")).unwrap_or_default();
        let platform_version = release.map(|r| vstr(r, "version")).unwrap_or_default();
        let name = {
            let n = vstr(b, "name");
            if n.is_empty() {
                fqbn.clone()
            } else {
                n
            }
        };
        boards.push(Board {
            name,
            fqbn,
            platform_id,
            platform_name,
            platform_version,
        });
    }
    boards.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then(a.fqbn.cmp(&b.fqbn))
    });
    boards.dedup_by(|a, b| a.fqbn == b.fqbn);
    Ok(boards)
}

pub fn parse_board_details(text: &str) -> Result<BoardDetails, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let mut options = Vec::new();
    if let Some(arr) = v.get("config_options").and_then(Value::as_array) {
        for o in arr {
            let option = vstr(o, "option");
            if option.is_empty() {
                continue;
            }
            let mut values: Vec<BoardOptionValue> = o
                .get("values")
                .and_then(Value::as_array)
                .map(|vals| {
                    vals.iter()
                        .filter_map(|val| {
                            let value = vstr(val, "value");
                            if value.is_empty() {
                                return None;
                            }
                            let label = {
                                let l = vstr(val, "value_label");
                                if l.is_empty() {
                                    value.clone()
                                } else {
                                    l
                                }
                            };
                            Some(BoardOptionValue {
                                value,
                                label,
                                selected: val
                                    .get("selected")
                                    .and_then(Value::as_bool)
                                    .unwrap_or(false),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            if !values.iter().any(|v| v.selected) {
                if let Some(first) = values.first_mut() {
                    first.selected = true;
                }
            }
            let option_label = {
                let l = vstr(o, "option_label");
                if l.is_empty() {
                    option.clone()
                } else {
                    l
                }
            };
            options.push(BoardOption {
                option,
                label: option_label,
                values,
            });
        }
    }
    Ok(BoardDetails {
        name: vstr(&v, "name"),
        fqbn: vstr(&v, "fqbn"),
        version: vstr(&v, "version"),
        options,
    })
}

fn parse_lib_details(
    details: &Value,
) -> (
    String,
    String,
    String,
    String,
    String,
    String,
    String,
    Vec<String>,
    Vec<String>,
) {
    let author = vstr(details, "author");
    let maintainer = vstr(details, "maintainer");
    let sentence = vstr(details, "sentence");
    let paragraph = clean_text(&vstr(details, "paragraph"));
    let website = vstr(details, "website");
    let category = vstr(details, "category");
    let version = vstr(details, "version");
    let architectures = details
        .get("architectures")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    let types = details
        .get("types")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    (
        author,
        maintainer,
        sentence,
        paragraph,
        website,
        category,
        version,
        architectures,
        types,
    )
}

pub fn parse_lib_search(text: &str) -> Result<Vec<Library>, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let arr = v
        .get("libraries")
        .and_then(Value::as_array)
        .ok_or_else(|| "missing `libraries` array".to_owned())?;
    let mut libs = Vec::with_capacity(arr.len());
    for l in arr {
        let name = vstr(l, "name");
        if name.is_empty() {
            continue;
        }
        let mut versions: Vec<String> = l
            .get("releases")
            .and_then(Value::as_object)
            .map(|m| m.keys().cloned().collect())
            .unwrap_or_default();
        if versions.is_empty() {
            if let Some(a) = l.get("available_versions").and_then(Value::as_array) {
                versions = a
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect();
            }
        }
        versions.sort_by(|a, b| compare_versions(a, b));
        versions.dedup();
        let latest_obj = l.get("latest").filter(|x| x.is_object());
        let latest_version = latest_obj
            .map(|o| vstr(o, "version"))
            .filter(|s| !s.is_empty())
            .or_else(|| versions.last().cloned());
        let details = latest_obj
            .or_else(|| {
                latest_version
                    .as_ref()
                    .and_then(|ver| l.get("releases").and_then(|r| r.get(ver)))
            })
            .or_else(|| {
                l.get("releases")
                    .and_then(|r| r.as_object())
                    .and_then(|m| m.values().next())
            });
        let (
            author,
            maintainer,
            sentence,
            paragraph,
            website,
            category,
            version,
            architectures,
            types,
        ) = match details {
            Some(d) => parse_lib_details(d),
            None => Default::default(),
        };
        libs.push(Library {
            name,
            author,
            maintainer,
            sentence,
            paragraph,
            website,
            category,
            architectures,
            types,
            version: if version.is_empty() {
                latest_version.clone().unwrap_or_default()
            } else {
                version
            },
            installed_version: None,
            available_versions: versions,
            latest_version,
            install_dir: None,
            provides_includes: Vec::new(),
        });
    }
    Ok(libs)
}

pub fn parse_lib_list(text: &str) -> Result<Vec<Library>, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let arr = v
        .get("installed_libraries")
        .and_then(Value::as_array)
        .ok_or_else(|| "missing `installed_libraries` array".to_owned())?;
    let mut libs = Vec::new();
    for entry in arr {
        // Each item is { "library": { ... } }; accept a bare library object too.
        let lib = entry.get("library").unwrap_or(entry);
        let name = vstr(lib, "name");
        if name.is_empty() {
            continue;
        }
        let (
            author,
            maintainer,
            sentence,
            paragraph,
            website,
            category,
            version,
            architectures,
            types,
        ) = parse_lib_details(lib);
        let install_dir = opt_string(lib, "install_dir").map(PathBuf::from);
        let provides_includes = lib
            .get("provides_includes")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        libs.push(Library {
            name,
            author,
            maintainer,
            sentence,
            paragraph,
            website,
            category,
            architectures,
            types,
            version: version.clone(),
            installed_version: if version.is_empty() {
                None
            } else {
                Some(version.clone())
            },
            available_versions: if version.is_empty() {
                vec![]
            } else {
                vec![version.clone()]
            },
            latest_version: if version.is_empty() {
                None
            } else {
                Some(version)
            },
            install_dir,
            provides_includes,
        });
    }
    libs.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok(libs)
}

fn parse_diagnostics_text(text: &str) -> Vec<Diagnostic> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(r"(?m)^(.+?):(\d+):(\d+):\s+(fatal error|error|warning|note):\s+(.+)$").unwrap()
    });
    let clean = strip_ansi(text);
    let mut out = Vec::new();
    for caps in re.captures_iter(&clean) {
        let file = caps[1].trim();
        let line: u32 = caps[2].parse().unwrap_or(0);
        let col: u32 = caps[3].parse().unwrap_or(0);
        let kind = &caps[4];
        let message = caps[5].trim();
        let severity = match kind {
            "warning" => Severity::Warning,
            "note" => Severity::Info,
            _ => Severity::Error,
        };
        // Linker / non-file pseudo paths are still useful, keep them.
        out.push(Diagnostic {
            severity,
            message: message.to_owned(),
            file: if file.is_empty() {
                None
            } else {
                Some(PathBuf::from(file))
            },
            line: if line == 0 { None } else { Some(line) },
            column: if col == 0 { None } else { Some(col) },
        });
    }
    out
}

fn json_diagnostics(builder: Option<&Value>) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    let Some(arr) = builder
        .and_then(|b| b.get("diagnostics"))
        .and_then(Value::as_array)
    else {
        return out;
    };
    for d in arr {
        let severity = match vstr(d, "severity").to_ascii_uppercase().as_str() {
            "ERROR" | "FATAL" => Severity::Error,
            "WARNING" | "WARN" => Severity::Warning,
            _ => Severity::Info,
        };
        let message = vstr(d, "message");
        if message.is_empty() {
            continue;
        }
        let line = d.get("line").and_then(Value::as_u64).unwrap_or(0) as u32;
        let column = d.get("column").and_then(Value::as_u64).unwrap_or(0) as u32;
        let file = opt_string(d, "file").map(PathBuf::from);
        out.push(Diagnostic {
            severity,
            message,
            file,
            line: if line == 0 { None } else { Some(line) },
            column: if column == 0 { None } else { Some(column) },
        });
    }
    out
}

fn diag_key(d: &Diagnostic) -> (String, Option<u32>, Option<u32>, String) {
    (
        d.file
            .as_ref()
            .map(|p| p.to_string_lossy().replace('\\', "/").to_lowercase())
            .unwrap_or_default(),
        d.line,
        d.column,
        d.severity.to_string(),
    )
}

fn merge_diagnostics(primary: Vec<Diagnostic>, extra: Vec<Diagnostic>) -> Vec<Diagnostic> {
    let mut seen: HashSet<(String, Option<u32>, Option<u32>, String)> = HashSet::new();
    let mut out = Vec::new();
    for d in primary {
        seen.insert(diag_key(&d));
        out.push(d);
    }
    for d in extra {
        let key = diag_key(&d);
        if seen.insert(key) {
            out.push(d);
        }
    }
    out
}

pub fn parse_compile_output(stdout: &str, stderr: &str, exit_success: bool) -> CompileOutcome {
    if let Some(v) = extract_json(stdout) {
        if v.get("compiler_out").is_some() || v.get("builder_result").is_some() {
            let compiler_out = v
                .get("compiler_out")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let compiler_err = v
                .get("compiler_err")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let builder = v.get("builder_result").filter(|x| x.is_object());
            let build_path = builder
                .and_then(|b| b.get("build_path"))
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(PathBuf::from);
            let memory: Vec<MemoryUsage> = builder
                .and_then(|b| b.get("executable_sections_size"))
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|s| {
                            let name = vstr(s, "name");
                            if name.is_empty() {
                                return None;
                            }
                            Some(MemoryUsage {
                                name,
                                size: s.get("size").and_then(Value::as_u64).unwrap_or(0),
                                max_size: s.get("max_size").and_then(Value::as_u64).unwrap_or(0),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            let from_json = json_diagnostics(builder);
            let from_text = parse_diagnostics_text(&compiler_err);
            let diagnostics = merge_diagnostics(from_json, from_text);
            let success = v
                .get("success")
                .and_then(Value::as_bool)
                .unwrap_or(exit_success)
                && exit_success;
            let error = opt_string(&v, "error");
            return CompileOutcome {
                success,
                compiler_out,
                compiler_err,
                error,
                build_path,
                diagnostics,
                memory,
                raw_stdout: stdout.to_owned(),
                raw_stderr: stderr.to_owned(),
            };
        }
    }

    // Plain-text fallback (very old CLI or unexpected failure).
    let diagnostics = merge_diagnostics(
        Vec::new(),
        parse_diagnostics_text(&format!("{stderr}\n{stdout}")),
    );
    let error = if exit_success {
        None
    } else {
        Some(
            strip_ansi(stderr)
                .lines()
                .rev()
                .map(str::trim)
                .find(|l| !l.is_empty())
                .unwrap_or("Compile failed")
                .to_owned(),
        )
    };
    CompileOutcome {
        success: exit_success,
        compiler_out: stdout.to_owned(),
        compiler_err: stderr.to_owned(),
        error,
        build_path: None,
        diagnostics,
        memory: Vec::new(),
        raw_stdout: stdout.to_owned(),
        raw_stderr: stderr.to_owned(),
    }
}

pub fn parse_upload_output(stdout: &str, stderr: &str, exit_success: bool) -> UploadOutcome {
    let parsed_out = extract_json(stdout);
    let parsed_err = extract_json(stderr);

    // Failure JSON (written to stderr by arduino-cli 1.x) or success JSON on stdout.
    let json = if parsed_err.as_ref().and_then(|v| v.get("error")).is_some()
        || (parsed_err.is_some() && parsed_out.is_none())
    {
        parsed_err.clone()
    } else if parsed_out
        .as_ref()
        .map(|v| v.get("stdout").is_some() || v.get("stderr").is_some() || v.get("error").is_some())
        .unwrap_or(false)
    {
        parsed_out.clone()
    } else {
        parsed_err
            .clone()
            .filter(|v| v.get("stdout").is_some() || v.get("error").is_some())
    };

    if let Some(v) = json {
        let nested = v.get("output");
        let error = opt_string(&v, "error");
        let json_out = v
            .get("stdout")
            .and_then(Value::as_str)
            .or_else(|| nested.and_then(|n| n.get("stdout")).and_then(Value::as_str))
            .unwrap_or("")
            .to_owned();
        let json_err = v
            .get("stderr")
            .and_then(Value::as_str)
            .or_else(|| nested.and_then(|n| n.get("stderr")).and_then(Value::as_str))
            .unwrap_or("")
            .to_owned();
        let success = exit_success && error.is_none();
        return UploadOutcome {
            success,
            stdout: json_out,
            stderr: json_err,
            error,
        };
    }

    let raw_out = strip_ansi(stdout).trim().to_owned();
    let raw_err = strip_ansi(stderr).trim().to_owned();
    let error = if exit_success {
        None
    } else {
        let msg = raw_err
            .lines()
            .rev()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .unwrap_or("Upload failed");
        Some(msg.to_owned())
    };
    UploadOutcome {
        success: exit_success,
        stdout: raw_out,
        stderr: raw_err,
        error,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CORE_LIST: &str = r#"{
      "platforms": [
        {
          "id": "arduino:avr",
          "maintainer": "Arduino",
          "website": "https://www.arduino.cc/",
          "email": "packages@arduino.cc",
          "indexed": true,
          "releases": {
            "1.6.2": {"name": "Arduino AVR Boards", "version": "1.6.2", "types": ["Arduino"], "boards": [{"name": "Arduino UNO"}], "missing_metadata": true, "compatible": true},
            "1.8.8": {"name": "Arduino AVR Boards", "version": "1.8.8", "types": ["Arduino"], "installed": true, "boards": [{"name": "Arduino UNO"}, {"name": "Arduino Nano"}], "help": {"online": "https://www.arduino.cc/en/Reference/HomePage"}, "compatible": true}
          },
          "installed_version": "1.8.8",
          "latest_version": "1.8.8"
        }
      ]
    }"#;

    const BOARD_LIST: &str = r#"{
      "detected_ports": [
        {"port": {"address": "COM3", "label": "COM3", "protocol": "serial", "protocol_label": "Serial Port", "properties": {"pid": "0043"}},
         "matching_boards": [{"name": "Arduino Uno", "fqbn": "arduino:avr:uno"}]},
        {"port": {"address": "COM8", "label": "COM8", "protocol": "serial", "protocol_label": "Serial Port", "properties": {}}},
        {"port": {"address": "192.168.1.50", "label": "office.local", "protocol": "network", "protocol_label": "Network Port", "properties": {}},
         "matching_boards": [{"name": "Arduino Nano ESP32", "fqbn": "arduino:esp32:nano_nora"}]}
      ]
    }"#;

    const BOARD_LISTALL: &str = r#"{
      "boards": [
        {"name": "Arduino UNO", "fqbn": "arduino:avr:uno", "platform": {"metadata": {"id": "arduino:avr"}, "release": {"name": "Arduino AVR Boards", "version": "1.8.8", "installed": true}}},
        {"name": "Arduino Nano", "fqbn": "arduino:avr:nano", "platform": {"metadata": {"id": "arduino:avr"}, "release": {"name": "Arduino AVR Boards", "version": "1.8.8", "installed": true}}}
      ]
    }"#;

    const BOARD_DETAILS_NANO: &str = r#"{
      "fqbn": "arduino:avr:nano", "name": "Arduino Nano", "version": "1.8.8",
      "config_options": [
        {"option": "cpu", "option_label": "Processor", "values": [
          {"value": "atmega328", "value_label": "ATmega328P", "selected": true},
          {"value": "atmega328old", "value_label": "ATmega328P (Old Bootloader)"},
          {"value": "atmega168", "value_label": "ATmega168"}
        ]}
      ]
    }"#;

    const LIB_SEARCH: &str = r#"{
      "libraries": [
        {
          "name": "Servo",
          "releases": {
            "1.1.8": {"author": "Michael Margolis, Arduino", "version": "1.1.8", "maintainer": "Arduino", "sentence": "Old", "paragraph": "Old"},
            "1.3.0": {"author": "Michael Margolis, Arduino", "version": "1.3.0", "maintainer": "Arduino", "sentence": "Allows Arduino boards to control a variety of servo motors.", "paragraph": "Line one.<br />Line two.", "website": "https://www.arduino.cc/reference/en/libraries/servo/", "category": "Device Control", "architectures": ["avr", "sam"], "types": ["Arduino"]}
          },
          "latest": {"author": "Michael Margolis, Arduino", "version": "1.3.0", "maintainer": "Arduino", "sentence": "Allows Arduino boards to control a variety of servo motors.", "paragraph": "Line one.<br />Line two.", "website": "https://www.arduino.cc/reference/en/libraries/servo/", "category": "Device Control", "architectures": ["avr", "sam"], "types": ["Arduino"]},
          "available_versions": ["1.1.8", "1.3.0"]
        }
      ]
    }"#;

    const LIB_LIST: &str = r#"{
      "installed_libraries": [
        {"library": {"name": "Servo", "author": "Michael Margolis, Arduino", "maintainer": "Arduino", "sentence": "Allows Arduino boards to control a variety of servo motors.", "paragraph": "Line one.<br />Line two.", "website": "https://www.arduino.cc/reference/en/libraries/servo/", "category": "Device Control", "architectures": ["avr"], "install_dir": "C:\\Users\\me\\Arduino\\libraries\\Servo", "version": "1.3.0", "provides_includes": ["Servo.h"]}}
      ]
    }"#;

    const COMPILE_OK: &str = r#"{
      "compiler_out": "Sketch uses 444 bytes (1%) of program storage space. Maximum is 32256 bytes.\nGlobal variables use 9 bytes (0%) of dynamic memory, leaving 2039 bytes for local variables. Maximum is 2048 bytes.\n",
      "compiler_err": "",
      "builder_result": {
        "build_path": "C:\\build\\Blink",
        "executable_sections_size": [
          {"name": "text", "size": 444, "max_size": 32256},
          {"name": "data", "size": 9, "max_size": 2048}
        ]
      }
    }"#;

    const COMPILE_ERR: &str = r#"{
      "compiler_out": "",
      "compiler_err": "C:\\sketch\\Broken\\Broken.ino: In function 'void setup()':\nC:\\sketch\\Broken\\Broken.ino:3:3: error: expected ';' before 'doesNotExist'\n   doesNotExist(1);\n   ^~~~~~~~~~~~\n",
      "builder_result": {
        "build_path": "C:\\build\\Broken",
        "diagnostics": [
          {"severity": "ERROR", "message": "expected ';' before 'doesNotExist'\n   doesNotExist(1);\n   ^~~~~~~~~~~~", "file": "C:\\sketch\\Broken\\Broken.ino", "line": 3, "column": 3}
        ]
      },
      "success": false,
      "error": "Error during build: exit status 1"
    }"#;

    #[test]
    fn parses_core_list() {
        let cores = parse_core_list(CORE_LIST).unwrap();
        assert_eq!(cores.len(), 1);
        let c = &cores[0];
        assert_eq!(c.id, "arduino:avr");
        assert_eq!(c.name, "Arduino AVR Boards");
        assert_eq!(c.installed_version.as_deref(), Some("1.8.8"));
        assert_eq!(c.latest_version.as_deref(), Some("1.8.8"));
        assert!(!c.has_update());
        assert_eq!(c.available_versions, vec!["1.6.2", "1.8.8"]);
        assert_eq!(c.boards, vec!["Arduino UNO", "Arduino Nano"]);
        assert!(c.is_installed());
    }

    #[test]
    fn core_update_detection() {
        let text = CORE_LIST.replace(
            "\"latest_version\": \"1.8.8\"",
            "\"latest_version\": \"2.0.0\"",
        );
        let cores = parse_core_list(&text).unwrap();
        assert!(cores[0].has_update());
    }

    #[test]
    fn parses_board_list_with_and_without_matching_boards() {
        let ports = parse_board_list(BOARD_LIST).unwrap();
        assert_eq!(ports.len(), 3);
        assert_eq!(ports[0].address, "COM3");
        assert_eq!(ports[0].board_name.as_deref(), Some("Arduino Uno"));
        assert_eq!(ports[0].fqbn.as_deref(), Some("arduino:avr:uno"));
        assert_eq!(ports[1].address, "COM8");
        assert!(ports[1].fqbn.is_none());
        assert_eq!(ports[2].protocol, "network");
        assert_eq!(ports[2].fqbn.as_deref(), Some("arduino:esp32:nano_nora"));
    }

    #[test]
    fn parses_board_listall() {
        let boards = parse_board_listall(BOARD_LISTALL).unwrap();
        assert_eq!(boards.len(), 2);
        // Sorted alphabetically: Nano before UNO
        assert_eq!(boards[0].fqbn, "arduino:avr:nano");
        assert_eq!(boards[1].platform_id, "arduino:avr");
        assert_eq!(boards[1].platform_version, "1.8.8");
    }

    #[test]
    fn parses_board_details_with_default_option() {
        let d = parse_board_details(BOARD_DETAILS_NANO).unwrap();
        assert_eq!(d.name, "Arduino Nano");
        assert_eq!(d.options.len(), 1);
        let opt = &d.options[0];
        assert_eq!(opt.option, "cpu");
        assert_eq!(opt.label, "Processor");
        let selected: Vec<_> = opt.values.iter().filter(|v| v.selected).collect();
        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0].value, "atmega328");
        // A board without options must yield an empty list, not an error.
        let empty =
            parse_board_details(r#"{"fqbn":"arduino:avr:uno","name":"Arduino UNO"}"#).unwrap();
        assert!(empty.options.is_empty());
    }

    #[test]
    fn parses_lib_search_and_list() {
        let libs = parse_lib_search(LIB_SEARCH).unwrap();
        assert_eq!(libs.len(), 1);
        let l = &libs[0];
        assert_eq!(l.name, "Servo");
        assert_eq!(l.author, "Michael Margolis, Arduino");
        assert_eq!(
            l.sentence,
            "Allows Arduino boards to control a variety of servo motors."
        );
        assert_eq!(l.paragraph, "Line one.\nLine two.");
        assert_eq!(l.category, "Device Control");
        assert_eq!(l.latest_version.as_deref(), Some("1.3.0"));
        assert_eq!(l.available_versions, vec!["1.1.8", "1.3.0"]);
        assert_eq!(l.architectures, vec!["avr", "sam"]);
        assert!(!l.has_update());

        let installed = parse_lib_list(LIB_LIST).unwrap();
        assert_eq!(installed.len(), 1);
        let i = &installed[0];
        assert_eq!(i.installed_version.as_deref(), Some("1.3.0"));
        assert!(i.has_update() == false);
        assert_eq!(i.include_header(), "Servo.h");
        assert!(i.install_dir.as_ref().unwrap().ends_with("Servo"));
    }

    #[test]
    fn parses_config_dump() {
        let cfg = parse_config_dump(r#"{"config":{"board_manager":{"additional_urls":["https://a/b.json"]},"directories":{"data":"C:\\data","user":"C:\\user"},"locale":"en"}}"#).unwrap();
        assert_eq!(cfg.data_dir, PathBuf::from("C:\\data"));
        assert_eq!(cfg.user_dir, PathBuf::from("C:\\user"));
        assert_eq!(cfg.additional_urls, vec!["https://a/b.json"]);
    }

    #[test]
    fn parses_compile_success() {
        let o = parse_compile_output(COMPILE_OK, "", true);
        assert!(o.success);
        assert_eq!(o.build_path.as_deref(), Some(Path::new("C:\\build\\Blink")));
        assert_eq!(o.memory.len(), 2);
        assert_eq!(o.memory[0].name, "text");
        assert_eq!(o.memory[0].size, 444);
        assert_eq!(o.memory[0].max_size, 32256);
        assert!((o.memory[0].percent() - 1.376).abs() < 0.01);
        assert!(o.diagnostics.is_empty());
        assert!(o.log_text().contains("Sketch uses 444 bytes"));
    }

    #[test]
    fn parses_compile_error_and_deduplicates_diagnostics() {
        let o = parse_compile_output(COMPILE_ERR, "", false);
        assert!(!o.success);
        assert_eq!(
            o.error.as_deref(),
            Some("Error during build: exit status 1")
        );
        assert_eq!(
            o.diagnostics.len(),
            1,
            "JSON + text diagnostics should merge without duplicates"
        );
        let d = &o.diagnostics[0];
        assert_eq!(d.severity, Severity::Error);
        assert_eq!(d.line, Some(3));
        assert_eq!(d.column, Some(3));
        assert_eq!(d.title(), "expected ';' before 'doesNotExist'");
        assert_eq!(d.location_label(), "Broken.ino:3:3");
        assert_eq!(o.error_count(), 1);
    }

    #[test]
    fn parses_text_diagnostics_for_warnings_and_notes() {
        let text = "\u{1b}[31mC:\\a\\b.ino:10:5: warning: unused variable 'x' [-Wunused-variable]\nC:\\a\\b.ino:12:1: note: declared here\nC:\\a\\b.ino:20:2: fatal error: missing.h: No such file or directory\u{1b}[0m";
        let d = parse_diagnostics_text(text);
        assert_eq!(d.len(), 3);
        assert_eq!(d[0].severity, Severity::Warning);
        assert_eq!(d[0].line, Some(10));
        assert!(d[0].message.contains("unused variable"));
        assert_eq!(d[1].severity, Severity::Info);
        assert_eq!(d[2].severity, Severity::Error);
    }

    #[test]
    fn parses_plain_compile_fallback() {
        let o = parse_compile_output("", "b.ino:1:2: error: nope\nerror: something\n", false);
        assert!(!o.success);
        assert_eq!(o.diagnostics.len(), 1);
        assert_eq!(o.error.as_deref(), Some("error: something"));
    }

    #[test]
    fn parses_upload_failure_json_on_stderr() {
        let err = "{\n  \"error\": \"Failed uploading: uploading error: exit status 1\",\n  \"output\": {\n    \"stdout\": \"\",\n    \"stderr\": \"Error: cannot open port COM99\\r\\nError: unable to open port COM99\\r\\n\"\n  }\n}";
        let o = parse_upload_output("", err, false);
        assert!(!o.success);
        assert_eq!(
            o.error.as_deref(),
            Some("Failed uploading: uploading error: exit status 1")
        );
        assert!(o.stderr.contains("cannot open port COM99"));
        assert!(o.log_text().contains("Failed uploading"));
        assert!(o.log_text().contains("cannot open port COM99"));
    }

    #[test]
    fn parses_upload_success_json_and_plain() {
        let o = parse_upload_output(
            r#"{"stdout":"avrdude done.  Thank you.\n","stderr":""}"#,
            "",
            true,
        );
        assert!(o.success);
        assert!(o.stdout.contains("avrdude done"));
        assert!(o.error.is_none());

        let plain = parse_upload_output("Uploading...\nDone.", "", true);
        assert!(plain.success);
        assert!(plain.stdout.contains("Done."));
    }

    #[test]
    fn parses_version_strings() {
        assert_eq!(
            parse_version(
                "arduino-cli  Version: 1.6.0 Commit: 50a0e80da Date: 2026-11-10T15:30:44Z"
            )
            .as_deref(),
            Some("1.6.0")
        );
        assert_eq!(
            parse_version("arduino-cli Version: 0.35.3 Commit: abc").as_deref(),
            Some("0.35.3")
        );
        assert_eq!(
            parse_version("arduino-cli 1.6.0").as_deref(),
            Some("arduino-cli 1.6.0")
        );
    }

    #[test]
    fn write_cli_config_preserves_existing_keys() {
        let dir = std::env::temp_dir().join(format!(
            "arduino-ride-cfg-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("arduino-cli.yaml");
        fs::write(
            &path,
            "logging:\n  level: info\nboard_manager:\n  additional_urls: []\n",
        )
        .unwrap();
        write_cli_config(
            &path,
            Some(Path::new("C:\\data")),
            Some(Path::new("C:\\user")),
            &["https://example.com/index.json".into()],
        )
        .unwrap();
        let text = fs::read_to_string(&path).unwrap();
        let v: serde_yaml::Value = serde_yaml::from_str(&text).unwrap();
        assert_eq!(v["logging"]["level"].as_str(), Some("info"));
        assert_eq!(v["locale"].as_str(), Some("en"));
        assert_eq!(v["directories"]["data"].as_str(), Some("C:\\data"));
        assert_eq!(
            v["board_manager"]["additional_urls"][0].as_str(),
            Some("https://example.com/index.json")
        );
        let _ = fs::remove_dir_all(dir);
    }
}
