//! Integration tests that run against a real `arduino-cli`.
//!
//! They are skipped unless `ARDUINO_RIDE_TEST_CLI` and `ARDUINO_RIDE_TEST_CONFIG_DIR`
//! are set. `scripts/integration-test.ps1` prepares an isolated CLI config,
//! installs the `arduino:avr` core and runs this file.

use arduino_ride::cli::{parse_compile_output, Cli};
use arduino_ride::model::*;
use arduino_ride::sketches::{create_sketch_in, DEFAULT_INO};
use std::fs;
use std::path::PathBuf;

fn test_cli() -> Option<Cli> {
    let cli_path = std::env::var("ARDUINO_RIDE_TEST_CLI").ok()?;
    let config_dir = std::env::var("ARDUINO_RIDE_TEST_CONFIG_DIR").ok()?;
    if !PathBuf::from(&cli_path).is_file() {
        return None;
    }
    Some(Cli::new(cli_path).with_config_dir(Some(PathBuf::from(config_dir))))
}

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "arduino-ride-it-{tag}-{}-{}",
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
fn real_cli_version_and_boards() {
    let Some(cli) = test_cli() else {
        eprintln!("skipping: set ARDUINO_RIDE_TEST_CLI and ARDUINO_RIDE_TEST_CONFIG_DIR");
        return;
    };
    let version = cli.version().expect("version");
    assert!(
        version.starts_with("1."),
        "unexpected CLI version: {version}"
    );

    let boards = cli.board_listall().expect("board listall");
    assert!(
        boards.iter().any(|b| b.fqbn == "arduino:avr:uno"),
        "arduino:avr core must be installed"
    );
    assert!(boards.iter().any(|b| b.fqbn == "arduino:avr:nano"));

    let cores = cli.core_list().expect("core list");
    let avr = cores
        .iter()
        .find(|c| c.id == "arduino:avr")
        .expect("arduino:avr installed");
    assert!(avr.installed_version.is_some());
    assert_eq!(avr.name, "Arduino AVR Boards");

    let dump = cli.config_dump().expect("config dump");
    assert!(dump.data_dir.is_dir());
    assert!(dump.user_dir.is_dir());

    let details = cli.board_details("arduino:avr:nano").expect("nano details");
    let cpu = details
        .options
        .iter()
        .find(|o| o.option == "cpu")
        .expect("cpu option");
    assert!(cpu.values.iter().any(|v| v.value == "atmega328old"));
    assert_eq!(cpu.values.iter().filter(|v| v.selected).count(), 1);
}

#[test]
fn real_cli_compiles_blink_and_reports_memory() {
    let Some(cli) = test_cli() else { return };
    let root = scratch("compile-ok");
    let sketch = create_sketch_in(&root.join("sketchbook"), "Blink", BLINK).unwrap();
    let build = root.join("build");
    let outcome = cli
        .compile(&CompileOptions {
            sketch_dir: sketch.dir.clone(),
            fqbn: Some("arduino:avr:uno".into()),
            board_options: Default::default(),
            build_path: build.clone(),
            verbose: false,
            clean: false,
            export_binaries: false,
            warnings: "None".into(),
            port: None,
            programmer: None,
        })
        .expect("spawn compile");
    assert!(outcome.success, "compile failed: {}", outcome.log_text());
    assert_eq!(
        outcome
            .diagnostics
            .iter()
            .filter(|d| d.severity == Severity::Error)
            .count(),
        0
    );
    let text = outcome
        .memory
        .iter()
        .find(|m| m.name == "text")
        .expect("text section");
    assert!(text.size > 0 && text.max_size == 32256);
    let data = outcome
        .memory
        .iter()
        .find(|m| m.name == "data")
        .expect("data section");
    assert!(data.size > 0 && data.max_size == 2048);
    assert!(outcome.log_text().contains("Sketch uses"));
    let built = outcome.build_path.unwrap_or(build);
    assert!(
        built.join("Blink.ino.hex").is_file(),
        "hex file missing in {}",
        built.display()
    );

    // Uploading without a board attached must fail gracefully with a parsed error.
    let up = cli
        .upload(&UploadOptions {
            sketch_dir: sketch.dir.clone(),
            fqbn: Some("arduino:avr:uno".into()),
            board_options: Default::default(),
            build_path: built,
            port: Some("COM254".into()),
            verbose: false,
            verify: false,
            programmer: None,
        })
        .expect("spawn upload");
    assert!(!up.success);
    assert!(up.error.is_some());
    assert!(!up.log_text().trim().is_empty());

    let _ = fs::remove_dir_all(root);
}

#[test]
fn real_cli_surfaces_compiler_errors_with_line_numbers() {
    let Some(cli) = test_cli() else { return };
    let root = scratch("compile-err");
    let code =
        "void setup() {\n  pinMode(LED_BUILTIN, OUTPUT)\n  doesNotExist(1);\n}\n\nvoid loop() {}\n";
    let sketch = create_sketch_in(&root.join("sketchbook"), "Broken", code).unwrap();
    let outcome = cli
        .compile(&CompileOptions {
            sketch_dir: sketch.dir.clone(),
            fqbn: Some("arduino:avr:uno".into()),
            board_options: Default::default(),
            build_path: root.join("build"),
            verbose: false,
            clean: false,
            export_binaries: false,
            warnings: "All".into(),
            port: None,
            programmer: None,
        })
        .expect("spawn compile");
    assert!(!outcome.success);
    let errors: Vec<_> = outcome
        .diagnostics
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .collect();
    assert!(
        !errors.is_empty(),
        "no errors parsed from:\n{}",
        outcome.log_text()
    );
    let d = errors
        .iter()
        .copied()
        .find(|d| d.message.contains("expected"))
        .unwrap_or(errors[0]);
    assert_eq!(d.line, Some(3), "diagnostic: {d:?}");
    assert!(d.file.as_ref().unwrap().ends_with("Broken.ino"));
    let _ = fs::remove_dir_all(root);
}

#[test]
fn real_cli_library_search_and_archive() {
    let Some(cli) = test_cli() else { return };
    let libs = cli.lib_search("Servo").expect("lib search");
    let servo = libs
        .iter()
        .find(|l| l.name == "Servo")
        .expect("Servo library in index");
    assert!(!servo.sentence.is_empty());
    assert!(servo.available_versions.iter().any(|v| v == "1.3.0"));
    let installed = cli.lib_list().expect("lib list");
    // Isolated test config may or may not have Servo installed; any entries must parse.
    for lib in &installed {
        assert!(!lib.name.is_empty());
        assert!(lib.installed_version.is_some());
    }
    assert!(cli.lib_search("   ").unwrap().is_empty());

    let root = scratch("archive");
    let sketch = create_sketch_in(&root.join("book"), "ArchiveMe", DEFAULT_INO).unwrap();
    let archive = root.join("ArchiveMe.zip");
    let out = cli.archive_sketch(&sketch.dir, &archive).expect("archive");
    assert!(out.success, "archive failed: {}", out.log_text());
    assert!(archive.is_file());
    let _ = fs::remove_dir_all(root);
}

const BLINK: &str = r#"// the setup function runs once when you press reset or power the board
void setup() {
  // initialize digital pin LED_BUILTIN as an output.
  pinMode(LED_BUILTIN, OUTPUT);
}

// the loop function runs over and over again forever
void loop() {
  digitalWrite(LED_BUILTIN, HIGH);   // turn the LED on (HIGH is the voltage level)
  delay(1000);                       // wait for a second
  digitalWrite(LED_BUILTIN, LOW);    // turn the LED off by making the voltage LOW
  delay(1000);                       // wait for a second
}
"#;

#[test]
fn compile_parser_handles_empty_output_defensively() {
    let o = parse_compile_output("", "", false);
    assert!(!o.success);
    assert!(o.diagnostics.is_empty());
}
