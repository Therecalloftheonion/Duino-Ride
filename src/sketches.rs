//! Sketch management: discovery, creation, loading, saving, files and examples.

use chrono::{Datelike, Local};
use std::collections::BTreeSet;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Default content of a brand-new sketch, identical to Arduino IDE 2.x.
pub const DEFAULT_INO: &str = "void setup() {\n  // put your setup code here, to run once:\n\n}\n\nvoid loop() {\n  // put your main code here, to run repeatedly:\n\n}\n";

#[derive(Debug)]
pub enum SketchError {
    Io { path: PathBuf, source: io::Error },
    NotFound(PathBuf),
    InvalidName { name: String, reason: String },
    InvalidSketch { dir: PathBuf, reason: String },
    AlreadyExists(PathBuf),
}

impl fmt::Display for SketchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SketchError::Io { path, source } => write!(f, "{}: {source}", path.display()),
            SketchError::NotFound(p) => write!(f, "Sketch not found: {}", p.display()),
            SketchError::InvalidName { name, reason } => {
                write!(f, "Invalid sketch name `{name}`: {reason}")
            }
            SketchError::InvalidSketch { dir, reason } => {
                write!(f, "{} is not a valid sketch: {reason}", dir.display())
            }
            SketchError::AlreadyExists(p) => {
                write!(f, "Destination already exists: {}", p.display())
            }
        }
    }
}

impl std::error::Error for SketchError {}

fn io_err(path: &Path, source: io::Error) -> SketchError {
    SketchError::Io {
        path: path.to_path_buf(),
        source,
    }
}

/// Canonicalizes a path and strips Windows' `\\?\` verbatim prefix so paths
/// remain readable and comparable with user-provided paths.
pub fn clean_path(path: &Path) -> PathBuf {
    let canon = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    strip_verbatim(canon)
}

#[cfg(windows)]
fn strip_verbatim(p: PathBuf) -> PathBuf {
    let s = p.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{rest}"))
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else {
        p
    }
}

#[cfg(not(windows))]
fn strip_verbatim(p: PathBuf) -> PathBuf {
    p
}

/// A loaded sketch directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sketch {
    pub name: String,
    pub dir: PathBuf,
    pub main_file: PathBuf,
    pub is_temporary: bool,
}

impl Sketch {
    /// Loads a sketch directory, requiring `<dir>/<dir-name>.ino`.
    pub fn load(dir: &Path) -> Result<Self, SketchError> {
        if !dir.is_dir() {
            return Err(SketchError::NotFound(dir.to_path_buf()));
        }
        let dir = clean_path(dir);
        let name = dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .ok_or_else(|| SketchError::InvalidSketch {
                dir: dir.clone(),
                reason: "the folder has no name".to_owned(),
            })?;
        validate_sketch_name(&name).map_err(|reason| SketchError::InvalidSketch {
            dir: dir.clone(),
            reason,
        })?;
        let exact = dir.join(format!("{name}.ino"));
        let main_file = if exact.is_file() {
            exact
        } else {
            // Be forgiving about case on case-insensitive file systems while
            // still reporting invalid sketch folders.
            let wanted = format!("{name}.ino").to_lowercase();
            let found = fs::read_dir(&dir)
                .map_err(|e| io_err(&dir, e))?
                .filter_map(Result::ok)
                .map(|e| e.path())
                .find(|p| {
                    p.is_file()
                        && p.file_name()
                            .map(|n| n.to_string_lossy().to_lowercase() == wanted)
                            .unwrap_or(false)
                });
            match found {
                Some(p) => clean_path(&p),
                None => {
                    return Err(SketchError::InvalidSketch {
                        dir: dir.clone(),
                        reason: format!(
                            "the main sketch file `{name}.ino` is missing (the sketch name must match its folder name)"
                        ),
                    })
                }
            }
        };
        Ok(Self {
            name,
            dir,
            main_file: clean_path(&main_file),
            is_temporary: false,
        })
    }

    /// All sketch source files in compilation order: main `.ino` first, then
    /// the remaining `.ino`/`.pde` files alphabetically.
    pub fn ino_files(&self) -> Vec<PathBuf> {
        let mut others: Vec<PathBuf> = Vec::new();
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return vec![self.main_file.clone()];
        };
        for e in entries.filter_map(Result::ok) {
            let p = e.path();
            if !p.is_file() || p == self.main_file {
                continue;
            }
            let ext = p
                .extension()
                .map(|x| x.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            if ext == "ino" || ext == "pde" {
                others.push(p);
            }
        }
        others.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()));
        let mut out = vec![self.main_file.clone()];
        out.extend(others);
        out
    }
}

/// Validate a sketch name using the Arduino CLI rules (safe filesystem subset).
pub fn validate_sketch_name(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("the name cannot be empty".to_owned());
    }
    if name.len() > 63 {
        return Err("the name cannot be longer than 63 characters".to_owned());
    }
    if name.starts_with('.') {
        return Err("the name cannot start with a dot".to_owned());
    }
    let first = name.chars().next().unwrap();
    if !first.is_ascii_alphanumeric() {
        return Err("the name must start with a letter or a number".to_owned());
    }
    if let Some(bad) = name
        .chars()
        .find(|c| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')))
    {
        return Err(format!(
            "the character `{bad}` is not allowed; use letters, numbers, dashes, dots and underscores"
        ));
    }
    if name.ends_with('.') {
        return Err("the name cannot end with a dot".to_owned());
    }
    Ok(())
}

/// Base name Arduino IDE generates for new sketches on a given day.
pub fn sketch_base_name(now: chrono::DateTime<Local>) -> String {
    const MONTHS: [&str; 12] = [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ];
    format!(
        "sketch_{}{}",
        MONTHS[(now.month() as usize).saturating_sub(1).min(11)],
        now.day()
    )
}

/// Picks the first free suffix (`a`, `b`, ..., `z`, `aa`, `ab`, ...).
pub fn next_sketch_name(base: &str, exists: impl Fn(&str) -> bool) -> String {
    for i in 0.. {
        let suffix = alpha_suffix(i);
        let candidate = format!("{base}{suffix}");
        if !exists(&candidate) {
            return candidate;
        }
    }
    unreachable!()
}

fn alpha_suffix(mut n: usize) -> String {
    let mut s = Vec::new();
    loop {
        s.push(b'a' + (n % 26) as u8);
        if n < 26 {
            break;
        }
        n = n / 26 - 1;
    }
    s.reverse();
    String::from_utf8(s).unwrap()
}

fn unique_suffix() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{}-{nanos}", std::process::id())
}

/// Creates a sketch in `parent/<name>/<name>.ino`.
pub fn create_sketch_in(parent: &Path, name: &str, content: &str) -> Result<Sketch, SketchError> {
    validate_sketch_name(name).map_err(|reason| SketchError::InvalidName {
        name: name.to_owned(),
        reason,
    })?;
    let dir = parent.join(name);
    if dir.exists() {
        return Err(SketchError::AlreadyExists(dir));
    }
    fs::create_dir_all(&dir).map_err(|e| io_err(&dir, e))?;
    let main_file = dir.join(format!("{name}.ino"));
    fs::write(&main_file, content).map_err(|e| io_err(&main_file, e))?;
    Sketch::load(&dir)
}

/// Creates an unsaved sketch in a unique temporary folder, mirroring Arduino
/// IDE's `sketch_<mon><day>` naming (without letter suffix until saved; the
/// Save As dialog suggests a free name).
pub fn create_untitled_sketch(
    unsaved_root: &Path,
    content: Option<&str>,
    now: chrono::DateTime<Local>,
) -> Result<Sketch, SketchError> {
    let name = sketch_base_name(now);
    let session = unsaved_root.join(format!("session-{}", unique_suffix()));
    let base = content.unwrap_or(DEFAULT_INO);
    let sketch = create_sketch_in(&session, &name, base)?;
    let mut sketch = sketch;
    sketch.is_temporary = true;
    Ok(sketch)
}

/// Creates an empty sketch in the sketchbook, using the next free daily name.
pub fn create_new_sketch_in_sketchbook(
    sketchbook: &Path,
    content: Option<&str>,
    now: chrono::DateTime<Local>,
) -> Result<Sketch, SketchError> {
    let base = sketch_base_name(now);
    let name = next_sketch_name(&base, |candidate| sketchbook.join(candidate).exists());
    create_sketch_in(sketchbook, &name, content.unwrap_or(DEFAULT_INO))
}

pub fn save_text_file(path: &Path, text: &str) -> Result<(), SketchError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| io_err(parent, e))?;
    }
    fs::write(path, text).map_err(|e| io_err(path, e))
}

/// A node in the sketchbook folder tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SketchTreeNode {
    pub name: String,
    pub path: PathBuf,
    pub is_sketch: bool,
    pub children: Vec<SketchTreeNode>,
}

impl SketchTreeNode {
    pub fn new(name: impl Into<String>, path: PathBuf, is_sketch: bool) -> Self {
        Self {
            name: name.into(),
            path,
            is_sketch,
            children: Vec::new(),
        }
    }
}

fn is_ignored_folder(name: &str) -> bool {
    let lower = name.to_lowercase();
    name.starts_with('.') || lower == "libraries" || lower == "hardware" || lower == "build"
}

/// Scans the sketchbook for sketches. A folder containing `<folder>.ino` is a
/// leaf sketch; other folders become expandable groups. Avoids symlink loops.
pub fn discover_sketchbook(root: &Path) -> SketchTreeNode {
    let mut node = SketchTreeNode::new(
        root.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Sketchbook".to_owned()),
        root.to_path_buf(),
        false,
    );
    if !root.is_dir() {
        return node;
    }
    let mut visited = BTreeSet::new();
    scan_dir(root, &mut node, 0, true, &mut visited);
    node
}

fn scan_dir(
    dir: &Path,
    node: &mut SketchTreeNode,
    depth: usize,
    is_root: bool,
    visited: &mut BTreeSet<PathBuf>,
) {
    if depth > 8 {
        return;
    }
    if let Ok(canon) = fs::canonicalize(dir) {
        if !visited.insert(canon) {
            return;
        }
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut items: Vec<PathBuf> = entries.filter_map(Result::ok).map(|e| e.path()).collect();
    items.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()));

    for path in items {
        if !path.is_dir() {
            continue;
        }
        let Some(name) = path.file_name().map(|n| n.to_string_lossy().into_owned()) else {
            continue;
        };
        if !is_root && name.starts_with('.') {
            continue;
        }
        if is_ignored_folder(&name) && (is_root || !Sketch::load(&path).is_ok()) {
            continue;
        }
        if Sketch::load(&path).is_ok() {
            node.children.push(SketchTreeNode::new(name, path, true));
        } else {
            let mut child = SketchTreeNode::new(name, path.clone(), false);
            scan_dir(&path, &mut child, depth + 1, false, visited);
            // Show folders even when empty? Empty folders are hidden like the Arduino IDE.
            if !child.children.is_empty() {
                node.children.push(child);
            }
        }
    }
}

fn is_source_extension(ext: &str) -> bool {
    matches!(
        ext,
        "ino"
            | "pde"
            | "c"
            | "cpp"
            | "cc"
            | "cxx"
            | "h"
            | "hpp"
            | "hh"
            | "s"
            | "json"
            | "md"
            | "txt"
            | "csv"
            | "properties"
            | "yaml"
            | "yml"
            | "toml"
    )
}

/// Files shown as editor tabs for a sketch. With `show_all == false`, only
/// sketch sources and common root metadata files are returned.
pub fn list_sketch_files(sketch: &Sketch, show_all: bool) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = Vec::new();
    walk_files(&sketch.dir, &sketch.dir, 0, show_all, &mut files);
    // Always include the main file, even if it was filtered out.
    if !files.iter().any(|p| same_path(p, &sketch.main_file)) {
        files.push(sketch.main_file.clone());
    }
    let main = sketch.main_file.clone();
    files.sort_by_key(|p| {
        let rel = p
            .strip_prefix(&sketch.dir)
            .unwrap_or(p)
            .to_string_lossy()
            .replace('\\', "/")
            .to_lowercase();
        let is_main = same_path(p, &main);
        let is_ino_root = rel.ends_with(".ino") || rel.ends_with(".pde");
        (
            if is_main {
                0
            } else if is_ino_root {
                1
            } else {
                2
            },
            rel,
        )
    });
    files.dedup();
    files
}

fn same_path(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => false,
    }
}

fn walk_files(root: &Path, dir: &Path, depth: usize, show_all: bool, out: &mut Vec<PathBuf>) {
    if depth > 4 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut items: Vec<PathBuf> = entries.filter_map(Result::ok).map(|e| e.path()).collect();
    items.sort();
    for path in items {
        let Some(name) = path.file_name().map(|n| n.to_string_lossy().into_owned()) else {
            continue;
        };
        if name.starts_with('.') {
            continue;
        }
        if path.is_dir() {
            let lower = name.to_lowercase();
            if depth == 0 && matches!(lower.as_str(), "build" | "libraries" | "hardware") {
                continue;
            }
            // The data folder holds SD-card assets; only show it with "show all files".
            if depth == 0 && lower == "data" && !show_all {
                continue;
            }
            walk_files(root, &path, depth + 1, show_all, out);
            continue;
        }
        if !path.is_file() {
            continue;
        }
        let rel = path.strip_prefix(root).unwrap_or(&path);
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let root_level = rel
            .parent()
            .map(|p| p.as_os_str().is_empty())
            .unwrap_or(true);
        // Always show root-level code/config; deeper files follow the filter,
        // except `src/` sources which are always sketch sources.
        let in_src = rel
            .components()
            .next()
            .map(|c| c.as_os_str().to_string_lossy().eq_ignore_ascii_case("src"))
            .unwrap_or(false);
        let hidden_by_pref = !show_all && !root_level && !in_src;
        if !hidden_by_pref && (show_all || is_source_extension(&ext)) {
            out.push(path);
        }
    }
}

fn copy_dir_recursive(src: &Path, dst: &Path, skip_top: &[&str]) -> io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || skip_top.iter().any(|s| s.eq_ignore_ascii_case(&name)) {
            continue;
        }
        let target = dst.join(&name);
        if path.is_dir() {
            copy_dir_recursive(&path, &target, &[])?;
        } else if path.is_file() {
            fs::copy(&path, &target)?;
        }
    }
    Ok(())
}

/// Copies an example sketch into
/// the unsaved area and returns it as a temporary sketch.
pub fn open_example_copy(example_dir: &Path, unsaved_root: &Path) -> Result<Sketch, SketchError> {
    let original = Sketch::load(example_dir)?;
    let session = unsaved_root.join(format!("example-{}", unique_suffix()));
    let dest = session.join(&original.name);
    copy_dir_recursive(&original.dir, &dest, &["build"]).map_err(|e| io_err(&dest, e))?;
    let mut sketch = Sketch::load(&dest)?;
    sketch.is_temporary = true;
    Ok(sketch)
}

/// Saves a sketch under a new name. `destination_ino` is the chosen
/// `<folder>/<name>.ino` path; the sketch is written to `<folder>/<name>/`.
/// Refuses to overwrite an existing sketch folder.
pub fn save_sketch_as(sketch: &Sketch, destination_ino: &Path) -> Result<Sketch, SketchError> {
    let file_name = destination_ino
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .ok_or_else(|| SketchError::InvalidName {
            name: String::new(),
            reason: "missing file name".to_owned(),
        })?;
    let stem = Path::new(&file_name)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let name = if stem.is_empty() {
        sketch.name.clone()
    } else {
        stem
    };
    validate_sketch_name(&name).map_err(|reason| SketchError::InvalidName {
        name: name.clone(),
        reason,
    })?;
    let parent = destination_ino
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    // Two common shapes:
    //  - `<sketchbook>/<Name>.ino`        -> `<sketchbook>/<Name>/<Name>.ino`
    //  - `<sketchbook>/<Name>/<Name>.ino` -> save into that folder directly
    let parent_is_named = parent
        .file_name()
        .map(|n| n.to_string_lossy() == name.as_str())
        .unwrap_or(false);
    let dest_dir = if parent_is_named {
        parent.clone()
    } else {
        parent.join(&name)
    };
    if dest_dir.exists() {
        return Err(SketchError::AlreadyExists(dest_dir));
    }
    fs::create_dir_all(&parent).map_err(|e| io_err(&parent, e))?;
    copy_dir_recursive(&sketch.dir, &dest_dir, &["build"]).map_err(|e| io_err(&dest_dir, e))?;
    // The copied main file still carries the old name; rename it to match
    // the new sketch folder (Arduino requires `<folder>/<folder>.ino`).
    let dest_main = dest_dir.join(format!("{name}.ino"));
    if let Some(old_name) = sketch.main_file.file_name() {
        let old_main = dest_dir.join(old_name);
        if old_main != dest_main && old_main.exists() && !dest_main.exists() {
            fs::rename(&old_main, &dest_main).map_err(|e| io_err(&dest_main, e))?;
        }
    }
    Sketch::load(&dest_dir)
}

/// Copies an arbitrary file into the sketch root. Returns the destination path.
pub fn add_file_to_sketch(
    sketch: &Sketch,
    source: &Path,
    replace: bool,
) -> Result<PathBuf, SketchError> {
    let name = source.file_name().ok_or_else(|| SketchError::InvalidName {
        name: String::new(),
        reason: "the selected file has no name".to_owned(),
    })?;
    let dest = sketch.dir.join(name);
    if dest.exists() && !replace {
        return Err(SketchError::AlreadyExists(dest));
    }
    fs::copy(source, &dest).map_err(|e| io_err(&dest, e))?;
    Ok(dest)
}

/// Renames a file inside the sketch folder. Refuses to overwrite.
pub fn rename_sketch_file(path: &Path, new_name: &str) -> Result<PathBuf, SketchError> {
    let new_name = new_name.trim();
    if new_name.is_empty() || new_name.contains(['/', '\\']) || new_name == "." || new_name == ".."
    {
        return Err(SketchError::InvalidName {
            name: new_name.to_owned(),
            reason: "enter a plain file name".to_owned(),
        });
    }
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let dest = parent.join(new_name);
    if dest.exists() && !same_path(&dest, path) {
        return Err(SketchError::AlreadyExists(dest));
    }
    fs::rename(path, &dest).map_err(|e| io_err(&dest, e))?;
    Ok(dest)
}

// ----------------------------------------------------------------------
// Examples
// ----------------------------------------------------------------------

/// A container of examples, mirroring Arduino IDE's menu hierarchy.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExampleGroup {
    pub name: String,
    pub examples: Vec<ExampleEntry>,
    pub children: Vec<ExampleGroup>,
}

impl ExampleGroup {
    pub fn is_empty(&self) -> bool {
        self.examples.is_empty() && self.children.iter().all(ExampleGroup::is_empty)
    }

    pub fn flat_examples(&self) -> Vec<&ExampleEntry> {
        let mut out: Vec<&ExampleEntry> = self.examples.iter().collect();
        for c in &self.children {
            out.extend(c.flat_examples());
        }
        out
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExampleEntry {
    pub name: String,
    pub dir: PathBuf,
}

/// Scans `dir` recursively for sketch folders (folders with `<name>.ino`),
/// building a tree grouped by sub-folders. If `dir` itself is a sketch it is
/// returned as the single example of the group.
pub fn scan_examples_root(name: &str, dir: &Path) -> ExampleGroup {
    let mut group = ExampleGroup {
        name: name.to_owned(),
        examples: Vec::new(),
        children: Vec::new(),
    };
    if let Ok(sketch) = Sketch::load(dir) {
        group.examples.push(ExampleEntry {
            name: sketch.name,
            dir: sketch.dir,
        });
        return group;
    }
    scan_examples_dir(dir, &mut group, 0);
    // Collapse single-child wrapper folders (e.g. examples/examples/...).
    group
}

fn scan_examples_dir(dir: &Path, group: &mut ExampleGroup, depth: usize) {
    if depth > 5 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.filter_map(Result::ok).map(|e| e.path()).collect();
    paths.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()));
    for path in paths {
        if !path.is_dir() {
            continue;
        }
        let Some(name) = path.file_name().map(|n| n.to_string_lossy().into_owned()) else {
            continue;
        };
        if name.starts_with('.') {
            continue;
        }
        match Sketch::load(&path) {
            Ok(sketch) => group.examples.push(ExampleEntry {
                name: sketch.name,
                dir: sketch.dir,
            }),
            Err(_) => {
                let mut child = ExampleGroup {
                    name,
                    examples: Vec::new(),
                    children: Vec::new(),
                };
                scan_examples_dir(&path, &mut child, depth + 1);
                if !child.is_empty() {
                    group.children.push(child);
                }
            }
        }
    }
}

pub fn examples_from_dir_container(name: &str, container: &Path) -> ExampleGroup {
    // Library `examples` folders are flat containers of sketches.
    scan_examples_root(name, container)
}

/// Built-in examples shipped with Arduino Ride.
pub fn builtin_examples_dir() -> Option<PathBuf> {
    if let Ok(dir) = std::env::var("ARDUINO_RIDE_EXAMPLES_DIR") {
        let p = PathBuf::from(dir);
        if p.is_dir() {
            return Some(p);
        }
    }
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            // Packaged layout: resources/examples next to the binary.
            candidates.push(dir.join("resources").join("examples"));
            // Development layout: <repo>/target/<profile>/arduino-ride(.exe).
            if let Some(root) = dir.parent().and_then(|p| p.parent()) {
                candidates.push(root.join("examples"));
            }
            candidates.push(dir.join("examples"));
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("examples"));
    }
    candidates.into_iter().find(|p| dir_contains_ino(p, 0))
}

fn dir_contains_ino(dir: &Path, depth: usize) -> bool {
    if !dir.is_dir() || depth > 2 {
        return false;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        if path.is_file() {
            if path
                .extension()
                .map(|e| e.eq_ignore_ascii_case("ino"))
                .unwrap_or(false)
            {
                return true;
            }
        } else if path.is_dir() && dir_contains_ino(&path, depth + 1) {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn temp_root(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "arduino-ride-sketches-{tag}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn validates_sketch_names() {
        assert!(validate_sketch_name("Blink").is_ok());
        assert!(validate_sketch_name("sketch_dec20a").is_ok());
        assert!(validate_sketch_name("My-Sketch_1.2").is_ok());
        assert!(validate_sketch_name("").is_err());
        assert!(validate_sketch_name(" leading").is_err());
        assert!(validate_sketch_name("bad/name").is_err());
        assert!(validate_sketch_name("bad name").is_err());
        assert!(validate_sketch_name(".hidden").is_err());
        assert!(validate_sketch_name("trailing.").is_err());
        assert!(validate_sketch_name(&"a".repeat(64)).is_err());
        assert!(validate_sketch_name(&"a".repeat(63)).is_ok());
    }

    #[test]
    fn daily_names_and_suffixes() {
        let now = Local.with_ymd_and_hms(2026, 12, 20, 10, 0, 0).unwrap();
        assert_eq!(sketch_base_name(now), "sketch_dec20");
        assert_eq!(alpha_suffix(0), "a");
        assert_eq!(alpha_suffix(25), "z");
        assert_eq!(alpha_suffix(26), "aa");
        assert_eq!(alpha_suffix(27), "ab");
        assert_eq!(next_sketch_name("sketch_dec20", |_| false), "sketch_dec20a");
        assert_eq!(
            next_sketch_name("sketch_dec20", |n| n == "sketch_dec20a"
                || n == "sketch_dec20b"),
            "sketch_dec20c"
        );
    }

    #[test]
    fn creates_and_loads_sketch() {
        let root = temp_root("create");
        let parent = root.join("sketchbook");
        let s = create_sketch_in(&parent, "Blink", DEFAULT_INO).unwrap();
        assert_eq!(s.name, "Blink");
        assert_eq!(s.main_file, parent.join("Blink").join("Blink.ino"));
        assert!(s.main_file.is_file());
        assert!(std::fs::read_to_string(&s.main_file)
            .unwrap()
            .contains("void setup()"));
        let loaded = Sketch::load(&s.dir).unwrap();
        assert_eq!(loaded.main_file, clean_path(&s.main_file));
        // Existing destination is rejected.
        assert!(matches!(
            create_sketch_in(&parent, "Blink", DEFAULT_INO),
            Err(SketchError::AlreadyExists(_))
        ));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn invalid_sketch_folder_is_reported() {
        let root = temp_root("invalid");
        let dir = root.join("Mismatch");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("Other.ino"), "").unwrap();
        assert!(matches!(
            Sketch::load(&dir),
            Err(SketchError::InvalidSketch { .. })
        ));
        fs::write(dir.join("Mismatch.ino"), "").unwrap();
        assert!(Sketch::load(&dir).is_ok());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn untitled_sketch_uses_temp_session() {
        let root = temp_root("untitled");
        let now = Local.with_ymd_and_hms(2026, 12, 20, 10, 0, 0).unwrap();
        let s = create_untitled_sketch(&root.join("unsaved"), None, now).unwrap();
        assert_eq!(s.name, "sketch_dec20");
        assert!(s.is_temporary);
        assert!(s.dir.starts_with(root.join("unsaved")));
        assert!(s.main_file.is_file());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn discovers_nested_sketchbook_tree() {
        let root = temp_root("discover");
        let book = root.join("Arduino");
        create_sketch_in(&book, "Blink", DEFAULT_INO).unwrap();
        let nested = book.join("project1");
        create_sketch_in(&nested, "CodeA", DEFAULT_INO).unwrap();
        create_sketch_in(&nested.join("CodeA"), "version2A", DEFAULT_INO).unwrap();
        // A folder inside a sketch is part of that sketch, not a separate sketch.
        create_sketch_in(&nested.join("CodeA"), "sub", DEFAULT_INO).unwrap();
        // Libraries folder must be ignored at sketchbook root.
        create_sketch_in(&book, "libraries", DEFAULT_INO).unwrap();

        let tree = discover_sketchbook(&book);
        let names: Vec<_> = tree
            .children
            .iter()
            .map(|c| (c.name.as_str(), c.is_sketch))
            .collect();
        assert_eq!(names, vec![("Blink", true), ("project1", false)]);
        let project = &tree.children[1];
        assert_eq!(project.children.len(), 1);
        assert_eq!(project.children[0].name, "CodeA");
        assert!(project.children[0].is_sketch);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn lists_files_in_expected_order_and_filters_data() {
        let root = temp_root("files");
        let s = create_sketch_in(&root, "Demo", DEFAULT_INO).unwrap();
        fs::write(s.dir.join("b.ino"), "// b").unwrap();
        fs::write(s.dir.join("a.ino"), "// a").unwrap();
        fs::write(s.dir.join("config.h"), "#pragma once").unwrap();
        fs::write(s.dir.join("debug_custom.json"), "{}").unwrap();
        fs::write(s.dir.join("notes.bin"), [0u8, 1, 2]).unwrap();
        fs::create_dir_all(s.dir.join("data")).unwrap();
        fs::write(s.dir.join("data").join("index.html"), "<h1>hi</h1>").unwrap();
        fs::create_dir_all(s.dir.join("src")).unwrap();
        fs::write(s.dir.join("src").join("helper.cpp"), "").unwrap();

        let files = list_sketch_files(&s, false);
        let rel: Vec<String> = files
            .iter()
            .map(|p| {
                p.strip_prefix(&s.dir)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .collect();
        assert_eq!(rel[0], "Demo.ino");
        assert!(rel.contains(&"a.ino".to_string()));
        assert!(rel.contains(&"b.ino".to_string()));
        assert!(rel.contains(&"config.h".to_string()));
        assert!(rel.contains(&"debug_custom.json".to_string()));
        assert!(rel.contains(&"src/helper.cpp".to_string()));
        assert!(!rel.contains(&"notes.bin".to_string()));
        assert!(!rel.contains(&"data/index.html".to_string()));
        // Ordering: main, other inos sorted, then the rest.
        assert_eq!(&rel[1..3], &["a.ino".to_string(), "b.ino".to_string()]);

        let all = list_sketch_files(&s, true);
        let rel_all: Vec<String> = all
            .iter()
            .map(|p| {
                p.strip_prefix(&s.dir)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .collect();
        assert!(rel_all.contains(&"notes.bin".to_string()));
        assert!(rel_all.contains(&"data/index.html".to_string()));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn save_as_copies_sketch_and_renames_main_file() {
        let root = temp_root("saveas");
        let src = create_sketch_in(&root.join("tmp"), "sketch_dec20", "void setup(){}").unwrap();
        fs::write(src.dir.join("extra.h"), "// header").unwrap();
        let dest_ino = root
            .join("sketchbook")
            .join("MyProject")
            .join("MyProject.ino");
        let saved = save_sketch_as(&src, &dest_ino).unwrap();
        assert_eq!(saved.name, "MyProject");
        assert!(!saved.is_temporary);
        assert_eq!(saved.main_file, clean_path(&dest_ino));
        assert!(saved.dir.join("extra.h").is_file());
        assert!(std::fs::read_to_string(&saved.main_file)
            .unwrap()
            .contains("void setup()"));
        // Existing destination is refused.
        assert!(matches!(
            save_sketch_as(&src, &dest_ino),
            Err(SketchError::AlreadyExists(_))
        ));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn scans_examples_recursively() {
        let root = temp_root("examples");
        let examples = root.join("examples");
        create_sketch_in(&examples.join("01.Basics"), "Blink", DEFAULT_INO).unwrap();
        create_sketch_in(&examples.join("01.Basics"), "BareMinimum", DEFAULT_INO).unwrap();
        create_sketch_in(&examples.join("02.Digital"), "Debounce", DEFAULT_INO).unwrap();
        let group = scan_examples_root("Built-in examples", &examples);
        assert_eq!(group.children.len(), 2);
        assert_eq!(group.children[0].name, "01.Basics");
        assert_eq!(group.children[0].examples.len(), 2);
        let names: Vec<_> = group
            .flat_examples()
            .iter()
            .map(|e| e.name.as_str())
            .collect();
        assert_eq!(names, vec!["BareMinimum", "Blink", "Debounce"]);

        let copy =
            open_example_copy(&group.children[0].examples[0].dir, &root.join("unsaved")).unwrap();
        assert!(copy.is_temporary);
        assert_eq!(copy.name, "BareMinimum");
        assert!(copy.main_file.is_file());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn add_rename_file_behaviours() {
        let root = temp_root("fileops");
        let s = create_sketch_in(&root.join("book"), "Demo", DEFAULT_INO).unwrap();
        let src = root.join("outside.txt");
        fs::write(&src, "hello").unwrap();
        let added = add_file_to_sketch(&s, &src, false).unwrap();
        assert_eq!(added, s.dir.join("outside.txt"));
        assert!(matches!(
            add_file_to_sketch(&s, &src, false),
            Err(SketchError::AlreadyExists(_))
        ));
        assert!(add_file_to_sketch(&s, &src, true).is_ok());
        let renamed = rename_sketch_file(&added, "renamed.txt").unwrap();
        assert!(renamed.is_file());
        assert!(!added.exists());
        assert!(rename_sketch_file(&renamed, "../escape.txt").is_err());
        let _ = fs::remove_dir_all(root);
    }
}
