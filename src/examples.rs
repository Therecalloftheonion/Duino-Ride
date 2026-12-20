//! Discovery of bundled, platform-library and user-library examples.

use crate::sketches::{scan_examples_root, ExampleGroup};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default)]
pub struct ExamplesCatalog {
    /// `File > Examples > Built-in examples` (shipped with Arduino Ride).
    pub builtin: Option<ExampleGroup>,
    /// Examples shipped inside installed platform libraries (EEPROM, Wire, ...).
    pub platform_libraries: Vec<ExampleGroup>,
    /// Examples inside libraries installed by the user.
    pub user_libraries: Vec<ExampleGroup>,
}

impl ExamplesCatalog {
    pub fn is_empty(&self) -> bool {
        self.builtin.is_none()
            && self.platform_libraries.is_empty()
            && self.user_libraries.is_empty()
    }

    /// Total number of example sketches discoverable in the catalog.
    pub fn example_count(&self) -> usize {
        let mut n = 0;
        if let Some(b) = &self.builtin {
            n += b.flat_examples().len();
        }
        for g in self
            .platform_libraries
            .iter()
            .chain(self.user_libraries.iter())
        {
            n += g.flat_examples().len();
        }
        n
    }
}

/// Builds the full examples catalog from local directories (no network needed).
pub fn load_catalog(
    builtin_root: Option<&Path>,
    data_dir: Option<&Path>,
    user_libraries_dir: Option<&Path>,
) -> ExamplesCatalog {
    let builtin = builtin_root
        .filter(|p| p.is_dir())
        .map(|p| scan_examples_root("Built-in examples", p))
        .filter(|g| !g.is_empty());
    let platform_libraries = data_dir.map(platform_library_examples).unwrap_or_default();
    let user_libraries = user_libraries_dir
        .map(user_library_examples)
        .unwrap_or_default();
    ExamplesCatalog {
        builtin,
        platform_libraries,
        user_libraries,
    }
}

/// Scans `data/packages/<packager>/hardware/<arch>/<version>/libraries/<lib>/examples`.
pub fn platform_library_examples(data_dir: &Path) -> Vec<ExampleGroup> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let packages = data_dir.join("packages");
    let Ok(packagers) = fs::read_dir(&packages) else {
        return out;
    };
    let mut packager_dirs: Vec<PathBuf> =
        packagers.filter_map(Result::ok).map(|e| e.path()).collect();
    packager_dirs.sort();
    for packager in packager_dirs {
        let hardware = packager.join("hardware");
        let Ok(arches) = fs::read_dir(&hardware) else {
            continue;
        };
        let mut arch_dirs: Vec<PathBuf> = arches.filter_map(Result::ok).map(|e| e.path()).collect();
        arch_dirs.sort();
        for arch in arch_dirs {
            let Ok(versions) = fs::read_dir(&arch) else {
                continue;
            };
            let mut version_dirs: Vec<PathBuf> = versions
                .filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| p.is_dir())
                .collect();
            // Newest version first so duplicates keep the newest copy.
            version_dirs.sort_by(|a, b| b.file_name().cmp(&a.file_name()));
            for version in version_dirs {
                let libraries = version.join("libraries");
                let Ok(libs) = fs::read_dir(&libraries) else {
                    continue;
                };
                for lib in libs.filter_map(Result::ok).map(|e| e.path()) {
                    let Some(name) = lib.file_name().map(|n| n.to_string_lossy().into_owned())
                    else {
                        continue;
                    };
                    let examples = lib.join("examples");
                    if !examples.is_dir() || !seen.insert(name.to_lowercase()) {
                        continue;
                    }
                    let group = scan_examples_root(&name, &examples);
                    if !group.is_empty() {
                        out.push(group);
                    }
                }
            }
        }
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

/// Scans `<user>/libraries/<lib>/examples`.
pub fn user_library_examples(user_libraries_dir: &Path) -> Vec<ExampleGroup> {
    let mut out = Vec::new();
    let Ok(libs) = fs::read_dir(user_libraries_dir) else {
        return out;
    };
    let mut lib_dirs: Vec<PathBuf> = libs.filter_map(Result::ok).map(|e| e.path()).collect();
    lib_dirs.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()));
    for lib in lib_dirs {
        if !lib.is_dir() {
            continue;
        }
        let Some(name) = lib.file_name().map(|n| n.to_string_lossy().into_owned()) else {
            continue;
        };
        if name.starts_with('.') {
            continue;
        }
        let examples = lib.join("examples");
        if !examples.is_dir() {
            continue;
        }
        let group = scan_examples_root(&name, &examples);
        if !group.is_empty() {
            out.push(group);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sketches::{create_sketch_in, DEFAULT_INO};

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "arduino-ride-examples-{tag}-{}-{}",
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
    fn discovers_platform_library_examples_newest_version_first() {
        let root = temp_dir("platform");
        let data = root.join("data");
        let lib_old = data.join("packages/arduino/hardware/avr/1.0.0/libraries/EEPROM/examples");
        let lib_new = data.join("packages/arduino/hardware/avr/1.8.8/libraries/EEPROM/examples");
        create_sketch_in(&lib_old, "OldOnly", DEFAULT_INO).unwrap();
        create_sketch_in(&lib_new, "eeprom_read", DEFAULT_INO).unwrap();
        create_sketch_in(&lib_new, "eeprom_write", DEFAULT_INO).unwrap();
        let wire = data.join("packages/arduino/hardware/avr/1.8.8/libraries/Wire/examples");
        create_sketch_in(&wire, "i2c_scanner", DEFAULT_INO).unwrap();

        let groups = platform_library_examples(&data);
        let names: Vec<_> = groups.iter().map(|g| g.name.as_str()).collect();
        assert_eq!(names, vec!["EEPROM", "Wire"]);
        let eeprom: Vec<_> = groups[0]
            .flat_examples()
            .iter()
            .map(|e| e.name.as_str())
            .collect();
        assert_eq!(eeprom, vec!["eeprom_read", "eeprom_write"]);
        let wire_examples: Vec<_> = groups[1]
            .flat_examples()
            .iter()
            .map(|e| e.name.as_str())
            .collect();
        assert_eq!(wire_examples, vec!["i2c_scanner"]);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn discovers_user_library_examples_and_skips_libs_without_examples() {
        let root = temp_dir("user");
        let libs = root.join("libraries");
        let servo = libs.join("Servo/examples");
        create_sketch_in(&servo, "Sweep", DEFAULT_INO).unwrap();
        create_sketch_in(&libs.join("NoExamples/src"), "Helper", DEFAULT_INO).unwrap();
        fs::create_dir_all(libs.join("EmptyLib")).unwrap();

        let groups = user_library_examples(&libs);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].name, "Servo");
        assert_eq!(groups[0].examples.len(), 1);
        assert_eq!(groups[0].examples[0].name, "Sweep");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn bundled_examples_resolve_like_sketches() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples");
        assert!(root.is_dir(), "bundled examples folder is missing");
        let catalog = load_catalog(Some(&root), None, None);
        assert_eq!(catalog.example_count(), 15);
        let names: Vec<String> = catalog
            .builtin
            .as_ref()
            .unwrap()
            .flat_examples()
            .iter()
            .map(|e| e.name.clone())
            .collect();
        for expected in [
            "BareMinimum",
            "Blink",
            "Fade",
            "BlinkWithoutDelay",
            "toneMelody",
            "Graph",
        ] {
            assert!(
                names.iter().any(|n| n == expected),
                "missing example {expected}"
            );
        }
        // Every bundled example has to be loadable as a valid sketch.
        for ex in catalog.builtin.as_ref().unwrap().flat_examples() {
            assert!(
                crate::sketches::Sketch::load(&ex.dir).is_ok(),
                "invalid example {}",
                ex.name
            );
        }
    }

    #[test]
    fn catalog_counts_all_groups() {
        let root = temp_dir("catalog");
        let builtin = root.join("examples");
        create_sketch_in(&builtin.join("01.Basics"), "Blink", DEFAULT_INO).unwrap();
        let data = root.join("data");
        let lib = data.join("packages/arduino/hardware/avr/1.8.8/libraries/SPI/examples");
        create_sketch_in(&lib, "BarometricPressureSensor", DEFAULT_INO).unwrap();
        let user = root.join("libraries");
        create_sketch_in(&user.join("Servo/examples"), "Sweep", DEFAULT_INO).unwrap();
        let catalog = load_catalog(Some(&builtin), Some(&data), Some(&user));
        assert_eq!(catalog.example_count(), 3);
        assert!(!catalog.is_empty());
        assert_eq!(
            catalog.builtin.as_ref().unwrap().children[0].name,
            "01.Basics"
        );
        assert_eq!(catalog.platform_libraries[0].name, "SPI");
        assert_eq!(catalog.user_libraries[0].name, "Servo");
        let _ = fs::remove_dir_all(root);
    }
}
