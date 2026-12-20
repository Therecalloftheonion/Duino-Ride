//! Arduino Ride quick setup — a self-contained installer and importer.
//!
//! Embeds the Arduino Ride executable, Arduino CLI, examples and docs, copies
//! them into the install folder, imports settings/libraries/cores from an
//! existing Arduino IDE and can optionally uninstall the original IDE app.

use arduino_ride::migrate::{self, MigrationPlan};
use arduino_ride::settings::{self, Settings};
use std::env;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const APP_EXE: &[u8] = include_bytes!("../../dist/arduino-ride.exe");
const MCP_EXE: &[u8] = include_bytes!("../../dist/ArduinoRide-MCP.exe");
const CLI_EXE: &[u8] = include_bytes!("../../tools/arduino-cli/arduino-cli.exe");
const README_MD: &str = include_str!("../../README.md");
const MCP_MD: &str = include_str!("../../docs/mcp.md");
const SIM_OLED_PNG: &[u8] = include_bytes!("../../docs/screenshots/sim-oled.png");
const SIM_OLED_32_PNG: &[u8] = include_bytes!("../../docs/screenshots/sim-oled-128x32.png");
const SIM_LCD_PNG: &[u8] = include_bytes!("../../docs/screenshots/sim-lcd-16x2.png");
const SIM_LCD_20X4_PNG: &[u8] = include_bytes!("../../docs/screenshots/sim-lcd-20x4.png");
const LICENSE_TXT: &str = include_str!("../../LICENSE.txt");

const EXAMPLE_FILES: &[(&str, &str)] = &[
    (
        "examples/01.Basics/AnalogReadSerial/AnalogReadSerial.ino",
        include_str!("../../examples/01.Basics/AnalogReadSerial/AnalogReadSerial.ino"),
    ),
    (
        "examples/01.Basics/BareMinimum/BareMinimum.ino",
        include_str!("../../examples/01.Basics/BareMinimum/BareMinimum.ino"),
    ),
    (
        "examples/01.Basics/Blink/Blink.ino",
        include_str!("../../examples/01.Basics/Blink/Blink.ino"),
    ),
    (
        "examples/01.Basics/DigitalReadSerial/DigitalReadSerial.ino",
        include_str!("../../examples/01.Basics/DigitalReadSerial/DigitalReadSerial.ino"),
    ),
    (
        "examples/01.Basics/Fade/Fade.ino",
        include_str!("../../examples/01.Basics/Fade/Fade.ino"),
    ),
    (
        "examples/01.Basics/ReadAnalogVoltage/ReadAnalogVoltage.ino",
        include_str!("../../examples/01.Basics/ReadAnalogVoltage/ReadAnalogVoltage.ino"),
    ),
    (
        "examples/02.Digital/BlinkWithoutDelay/BlinkWithoutDelay.ino",
        include_str!("../../examples/02.Digital/BlinkWithoutDelay/BlinkWithoutDelay.ino"),
    ),
    (
        "examples/02.Digital/Button/Button.ino",
        include_str!("../../examples/02.Digital/Button/Button.ino"),
    ),
    (
        "examples/02.Digital/Debounce/Debounce.ino",
        include_str!("../../examples/02.Digital/Debounce/Debounce.ino"),
    ),
    (
        "examples/02.Digital/StateChangeDetection/StateChangeDetection.ino",
        include_str!("../../examples/02.Digital/StateChangeDetection/StateChangeDetection.ino"),
    ),
    (
        "examples/02.Digital/toneMelody/pitches.h",
        include_str!("../../examples/02.Digital/toneMelody/pitches.h"),
    ),
    (
        "examples/02.Digital/toneMelody/toneMelody.ino",
        include_str!("../../examples/02.Digital/toneMelody/toneMelody.ino"),
    ),
    (
        "examples/03.Analog/AnalogInput/AnalogInput.ino",
        include_str!("../../examples/03.Analog/AnalogInput/AnalogInput.ino"),
    ),
    (
        "examples/03.Analog/Smoothing/Smoothing.ino",
        include_str!("../../examples/03.Analog/Smoothing/Smoothing.ino"),
    ),
    (
        "examples/04.Communication/ASCIITable/ASCIITable.ino",
        include_str!("../../examples/04.Communication/ASCIITable/ASCIITable.ino"),
    ),
    (
        "examples/04.Communication/Graph/Graph.ino",
        include_str!("../../examples/04.Communication/Graph/Graph.ino"),
    ),
];

const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Default)]
struct Args {
    silent: bool,
    install_dir: Option<PathBuf>,
    do_import: bool,
    keep_both: bool,
    no_shell_integration: bool,
    launch: Option<bool>,
    original_ide_path: Option<PathBuf>,
    show_help: bool,
    show_version: bool,
}

fn parse_args() -> Result<Args, String> {
    let mut args = Args {
        do_import: true,
        keep_both: true,
        ..Default::default()
    };
    let mut it = env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--silent" | "-s" => args.silent = true,
            "--import" => args.do_import = true,
            "--no-import" => args.do_import = false,
            "--keep-both" => args.keep_both = true,
            "--uninstall-original" => args.keep_both = false,
            "--no-shell-integration" => args.no_shell_integration = true,
            "--launch" => args.launch = Some(true),
            "--no-launch" => args.launch = Some(false),
            "--help" | "-h" => args.show_help = true,
            "--version" | "-V" => args.show_version = true,
            "--install-dir" => {
                let value = it
                    .next()
                    .ok_or_else(|| "--install-dir requires a path".to_owned())?;
                args.install_dir = Some(PathBuf::from(value));
            }
            "--original-ide-path" => {
                let value = it
                    .next()
                    .ok_or_else(|| "--original-ide-path requires a path".to_owned())?;
                args.original_ide_path = Some(PathBuf::from(value));
            }
            other if other.starts_with("--install-dir=") => {
                args.install_dir = Some(PathBuf::from(&other["--install-dir=".len()..]));
            }
            other if other.starts_with("--original-ide-path=") => {
                args.original_ide_path =
                    Some(PathBuf::from(&other["--original-ide-path=".len()..]));
            }
            other => {
                return Err(format!(
                    "Unknown option: {other}\nRun with --help to see available options."
                ));
            }
        }
    }
    Ok(args)
}

fn help_text() -> String {
    format!(
        r#"Arduino Ride {VERSION} - Quick Setup

Installs Arduino Ride (with bundled Arduino CLI, examples and the Arduino
Ride AI MCP server for hardware simulation), imports your existing Arduino IDE
settings, sketches, libraries, cores and board URLs, and lets you keep both
IDEs or uninstall the original Arduino IDE application.

USAGE:
    ArduinoRide-Setup.exe [OPTIONS]

OPTIONS:
    -s, --silent                 Unattended install (no prompts)
        --install-dir <DIR>      Install folder (default: %LOCALAPPDATA%\Programs\Arduino Ride)
        --import                 Import the existing Arduino IDE setup (default)
        --no-import              Do not import settings/libraries/cores
        --keep-both              Keep the original Arduino IDE installed (default)
        --uninstall-original     Uninstall the original Arduino IDE after importing;
                                 sketchbook, libraries and cores are always kept
        --original-ide-path <DIR>  Portable Arduino IDE folder to detect/uninstall
        --no-shell-integration   Do not create shortcuts or an uninstall registry entry
        --launch / --no-launch   Launch Arduino Ride after installing
    -h, --help                   Show this help
    -V, --version                Show version
"#
    )
}

fn default_install_dir() -> PathBuf {
    if cfg!(windows) {
        if let Some(local) = env::var_os("LOCALAPPDATA") {
            return PathBuf::from(local).join("Programs").join("Arduino Ride");
        }
    }
    if let Some(home) = env::var_os("HOME").or_else(|| env::var_os("USERPROFILE")) {
        return PathBuf::from(home)
            .join(".local")
            .join("share")
            .join("Arduino Ride");
    }
    PathBuf::from("Arduino Ride")
}

fn prompt(question: &str, default_yes: bool) -> Result<bool, String> {
    let hint = if default_yes { "[Y/n]" } else { "[y/N]" };
    print!("{question} {hint} ");
    io::stdout().flush().map_err(|e| e.to_string())?;
    let mut line = String::new();
    io::stdin()
        .read_line(&mut line)
        .map_err(|e| format!("Could not read input: {e}"))?;
    let answer = line.trim().to_ascii_lowercase();
    if answer.is_empty() {
        Ok(default_yes)
    } else {
        Ok(matches!(answer.as_str(), "y" | "yes" | "1" | "true"))
    }
}

fn prompt_choice(question: &str, default: &str, choices: &[&str]) -> Result<String, String> {
    println!();
    println!("{question}");
    for (i, choice) in choices.iter().enumerate() {
        println!("  [{}] {choice}", i + 1);
    }
    print!("Choose 1-{} (default {default}): ", choices.len());
    io::stdout().flush().map_err(|e| e.to_string())?;
    let mut line = String::new();
    io::stdin()
        .read_line(&mut line)
        .map_err(|e| format!("Could not read input: {e}"))?;
    let answer = line.trim();
    if answer.is_empty() {
        Ok(default.to_owned())
    } else {
        Ok(answer.to_owned())
    }
}

fn print_plan(plan: &MigrationPlan) {
    if !plan.sources.is_empty() {
        println!("Found existing Arduino configuration:");
        for source in &plan.sources {
            println!("  - {source}");
        }
    }
    if !plan.has_original_setup && plan.sources.is_empty() {
        println!("No existing Arduino IDE configuration was found.");
        return;
    }
    println!(
        "Inventory: {} libraries ({} user), {} cores, {} sketches, {} recent sketches, {} board URLs",
        plan.total_libraries(),
        plan.user_libraries,
        plan.installed_cores,
        plan.sketches,
        plan.recent_sketches,
        plan.board_urls
    );
    if let Some(dir) = &plan.user_dir {
        println!("Sketchbook/libraries: {}", dir.display());
    }
    if let Some(dir) = &plan.data_dir {
        println!("Cores/packages:       {}", dir.display());
    }
    if let Some(install) = &plan.original_install {
        println!("Original IDE app:     {}", install.describe());
    }
}

fn write_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Could not create folder {}: {e}", parent.display()))?;
    }
    fs::write(path, bytes).map_err(|e| format!("Could not write {}: {e}", path.display()))
}

fn install_files(install_dir: &Path) -> Result<(), String> {
    fs::create_dir_all(install_dir).map_err(|e| {
        format!(
            "Could not create install folder {}: {e}",
            install_dir.display()
        )
    })?;
    let exe_path = install_dir.join(if cfg!(windows) {
        "arduino-ride.exe"
    } else {
        "arduino-ride"
    });
    write_file(&exe_path, APP_EXE)?;
    write_file(
        &install_dir.join(if cfg!(windows) {
            "arduino-ride-mcp.exe"
        } else {
            "arduino-ride-mcp"
        }),
        MCP_EXE,
    )?;
    write_file(
        &install_dir.join(if cfg!(windows) {
            "arduino-cli.exe"
        } else {
            "arduino-cli"
        }),
        CLI_EXE,
    )?;
    for (rel, content) in EXAMPLE_FILES {
        write_file(&install_dir.join(rel), content.as_bytes())?;
    }
    write_file(&install_dir.join("README.md"), README_MD.as_bytes())?;
    write_file(&install_dir.join("docs").join("mcp.md"), MCP_MD.as_bytes())?;
    write_file(
        &install_dir
            .join("docs")
            .join("screenshots")
            .join("sim-oled.png"),
        SIM_OLED_PNG,
    )?;
    write_file(
        &install_dir
            .join("docs")
            .join("screenshots")
            .join("sim-oled-128x32.png"),
        SIM_OLED_32_PNG,
    )?;
    write_file(
        &install_dir
            .join("docs")
            .join("screenshots")
            .join("sim-lcd-16x2.png"),
        SIM_LCD_PNG,
    )?;
    write_file(
        &install_dir
            .join("docs")
            .join("screenshots")
            .join("sim-lcd-20x4.png"),
        SIM_LCD_20X4_PNG,
    )?;
    write_file(&install_dir.join("LICENSE.txt"), LICENSE_TXT.as_bytes())?;
    write_uninstaller(install_dir)?;
    Ok(())
}

fn ps_single_quote(s: &str) -> String {
    s.replace('\'', "''")
}

fn write_uninstaller(install_dir: &Path) -> Result<(), String> {
    let dir = install_dir.to_string_lossy().replace('/', "\\");
    let dir_ps = ps_single_quote(&dir);
    let script = format!(
        r#"# Removes Arduino Ride. Your Arduino sketchbook, libraries and cores are NOT touched.
$ErrorActionPreference = 'SilentlyContinue'
$dir = '{dir_ps}'
$desktop = [Environment]::GetFolderPath('Desktop')
Remove-Item (Join-Path $desktop 'Arduino Ride.lnk') -Force
$startMenu = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\Arduino Ride.lnk'
Remove-Item $startMenu -Force
Remove-Item 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\ArduinoRide' -Recurse -Force
Start-Process -FilePath 'cmd.exe' -ArgumentList '/c', ('timeout /t 1 /nobreak >nul & rmdir /s /q "' + $dir + '"') -WindowStyle Hidden
"#,
        dir_ps = dir_ps
    );
    write_file(&install_dir.join("uninstall.ps1"), script.as_bytes())
}

#[cfg(windows)]
fn create_shortcuts(install_dir: &Path) -> Result<(), String> {
    let exe = install_dir.join("arduino-ride.exe");
    let script = r#"$ErrorActionPreference = 'Stop'
$ws = New-Object -ComObject WScript.Shell
function New-ArduinoRideShortcut([string]$path) {
  $s = $ws.CreateShortcut($path)
  $s.TargetPath = $env:ARDUINO_RIDE_LNK_TARGET
  $s.WorkingDirectory = $env:ARDUINO_RIDE_LNK_WORKDIR
  $s.IconLocation = "$env:ARDUINO_RIDE_LNK_TARGET,0"
  $s.Description = 'Arduino Ride'
  $s.Save()
}
New-ArduinoRideShortcut (Join-Path ([Environment]::GetFolderPath('Desktop')) 'Arduino Ride.lnk')
New-ArduinoRideShortcut (Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\Arduino Ride.lnk')
"#;
    let mut cmd = Command::new("powershell.exe");
    cmd.args([
        "-NoProfile",
        "-ExecutionPolicy",
        "Bypass",
        "-Command",
        script,
    ])
    .env("ARDUINO_RIDE_LNK_TARGET", &exe)
    .env("ARDUINO_RIDE_LNK_WORKDIR", install_dir)
    .stdout(std::process::Stdio::null())
    .stderr(std::process::Stdio::null());
    cmd.creation_flags(CREATE_NO_WINDOW);
    let status = cmd
        .status()
        .map_err(|e| format!("Could not start PowerShell for shortcuts: {e}"))?;
    if !status.success() {
        return Err(format!("Shortcut creation failed ({status})"));
    }
    Ok(())
}

#[cfg(not(windows))]
fn create_shortcuts(_install_dir: &Path) -> Result<(), String> {
    Err("Shortcut creation is only implemented on Windows".to_owned())
}

#[cfg(windows)]
fn register_uninstall(install_dir: &Path) -> Result<(), String> {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (key, _) = hkcu
        .create_subkey(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\ArduinoRide")
        .map_err(|e| format!("Could not create uninstall registry key: {e}"))?;
    let exe = install_dir.join("arduino-ride.exe");
    let uninstall_ps1 = install_dir.join("uninstall.ps1");
    let uninstall_cmd = format!(
        "powershell.exe -NoProfile -ExecutionPolicy Bypass -File \"{}\"",
        uninstall_ps1.display()
    );
    key.set_value("DisplayName", &"Arduino Ride".to_owned())
        .map_err(|e| e.to_string())?;
    key.set_value("DisplayVersion", &VERSION.to_owned())
        .map_err(|e| e.to_string())?;
    key.set_value("Publisher", &"Arduino Ride".to_owned())
        .map_err(|e| e.to_string())?;
    key.set_value(
        "InstallLocation",
        &install_dir.to_string_lossy().into_owned(),
    )
    .map_err(|e| e.to_string())?;
    key.set_value("DisplayIcon", &format!("{},0", exe.to_string_lossy()))
        .map_err(|e| e.to_string())?;
    key.set_value("UninstallString", &uninstall_cmd)
        .map_err(|e| e.to_string())?;
    key.set_value("NoModify", &1u32)
        .map_err(|e| e.to_string())?;
    key.set_value("NoRepair", &1u32)
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(not(windows))]
fn register_uninstall(_install_dir: &Path) -> Result<(), String> {
    Ok(())
}

fn run_import(plan: &MigrationPlan, do_import: bool) -> Result<Option<String>, String> {
    let cfg_dir = settings::config_dir();
    fs::create_dir_all(&cfg_dir)
        .map_err(|e| format!("Could not create config folder {}: {e}", cfg_dir.display()))?;
    let settings_file = cfg_dir.join("settings.json");
    let mut app_settings = Settings::load_or_default(&settings_file);
    let skip_import = !do_import || (!plan.has_original_setup && !plan.has_any_data());
    if !skip_import {
        migrate::apply_plan_to_settings(plan, &mut app_settings);
    }
    app_settings.import_prompt_done = true;
    app_settings
        .save_to(&settings_file)
        .map_err(|e| format!("Could not write {}: {e}", settings_file.display()))?;

    let cli_config = cfg_dir.join("arduino-cli.yaml");
    migrate::sync_cli_config(&app_settings, &cli_config)
        .map_err(|e| format!("Could not write {}: {e}", cli_config.display()))?;

    if skip_import {
        Ok(None)
    } else {
        Ok(Some(format!(
            "{} settings, {} libraries, {} cores, {} sketches{}",
            plan.prefs.value_count(),
            plan.total_libraries(),
            plan.installed_cores,
            plan.sketches,
            if plan.recent_sketches > 0 {
                format!(", {} recent sketches", plan.recent_sketches)
            } else {
                String::new()
            }
        )))
    }
}

fn launch_app(install_dir: &Path) -> Result<(), String> {
    let exe = if cfg!(windows) {
        install_dir.join("arduino-ride.exe")
    } else {
        install_dir.join("arduino-ride")
    };
    #[cfg(windows)]
    {
        Command::new(&exe)
            .current_dir(install_dir)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("Could not start {}: {e}", exe.display()))
    }
    #[cfg(not(windows))]
    {
        Command::new(&exe)
            .current_dir(install_dir)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("Could not start {}: {e}", exe.display()))
    }
}

fn run() -> Result<(), String> {
    let args = parse_args()?;
    if args.show_help {
        print!("{}", help_text());
        return Ok(());
    }
    if args.show_version {
        println!("Arduino Ride setup {VERSION}");
        return Ok(());
    }
    if !args.silent {
        println!("============================================================");
        println!("  Arduino Ride {VERSION} - Quick Setup");
        println!("============================================================");
        println!();
    }

    // ---- Discover original setup ------------------------------------------
    let mut search = migrate::SearchPaths::current();
    if let Some(p) = &args.original_ide_path {
        search.original_install_override = Some(p.clone());
    }
    let plan = migrate::discover_with(&search);
    if !args.silent {
        print_plan(&plan);
        println!();
    }

    let mut do_import = args.do_import;
    let mut keep_both = args.keep_both;
    let has_importable = plan.has_original_setup || plan.has_any_data();

    if !args.silent {
        if has_importable {
            do_import = prompt(
                "Import settings, libraries, cores and board packages from Arduino IDE?",
                true,
            )?;
        } else {
            println!("No existing Arduino IDE setup found; proceeding with defaults.");
            do_import = false;
        }
        if do_import {
            if let Some(install) = &plan.original_install {
                let choice = prompt_choice(
                    &format!(
                        "After importing, what should happen to {}?",
                        install.describe()
                    ),
                    "1",
                    &[
                        "Keep both IDEs installed (recommended) - they share libraries and cores",
                        "Uninstall the original Arduino IDE app (sketchbook, libraries and cores are kept)",
                    ],
                )?;
                keep_both = choice.trim() != "2";
            }
        }
    } else if !keep_both && !has_importable {
        // No original setup at all: nothing to uninstall.
        keep_both = true;
    }

    let install_dir = args.install_dir.clone().unwrap_or_else(default_install_dir);
    if !args.silent {
        let answer = prompt(
            &format!("Install Arduino Ride to \"{}\"?", install_dir.display()),
            true,
        )?;
        if !answer {
            println!("Setup cancelled.");
            return Ok(());
        }
    }

    // ---- Install files ----------------------------------------------------
    if !args.silent {
        println!();
        println!("[1/5] Copying Arduino Ride, Arduino CLI and examples...");
    }
    install_files(&install_dir)?;

    let import_summary = if !args.silent {
        println!("[2/5] Importing Arduino IDE settings, libraries and cores...");
        run_import(&plan, do_import)?
    } else {
        run_import(&plan, do_import)?
    };
    if !args.silent {
        match &import_summary {
            Some(summary) => println!("      Imported: {summary}"),
            None => println!("      No import requested."),
        }
    }

    let mut shell_warning: Option<String> = None;
    if !args.no_shell_integration {
        if !args.silent {
            println!("[3/5] Creating Desktop and Start Menu shortcuts...");
        }
        if let Err(e) = create_shortcuts(&install_dir) {
            shell_warning = Some(e);
        }
        if let Err(e) = register_uninstall(&install_dir) {
            shell_warning = Some(e);
        }
        if !args.silent {
            println!("[4/5] Registering Arduino Ride in Apps & Features...");
        }
    } else if !args.silent {
        println!("[3/5] Skipping shortcuts (--no-shell-integration).");
        println!("[4/5] Skipping Apps & Features registration.");
    }

    // ---- Optional uninstall of the original IDE ---------------------------
    let mut uninstall_warning: Option<String> = None;
    if do_import && !keep_both {
        if let Some(install) = &plan.original_install {
            if !args.silent {
                println!("[5/5] Uninstalling the original Arduino IDE application...");
            }
            match migrate::uninstall_original_ide(install, !args.silent) {
                Ok(message) => {
                    if !args.silent {
                        println!("      {message}");
                    }
                }
                Err(e) => uninstall_warning = Some(e),
            }
        } else if !args.silent {
            println!("[5/5] No uninstallable original Arduino IDE found; keeping everything.");
        }
    } else if !args.silent {
        println!("[5/5] Keeping the original Arduino IDE (both can be used side by side).");
    }

    if !args.silent {
        println!();
        println!("Arduino Ride {VERSION} installed successfully.");
        println!(
            "  App:      {}",
            install_dir.join("arduino-ride.exe").display()
        );
        println!(
            "  AI MCP:   {}  (see docs\\mcp.md, --print-config)",
            install_dir.join("arduino-ride-mcp.exe").display()
        );
        println!(
            "  CLI:      {}",
            install_dir.join("arduino-cli.exe").display()
        );
        println!("  Examples: {}", install_dir.join("examples").display());
        if let Some(summary) = &import_summary {
            println!("  Imported: {summary}");
        }
        if let Some(w) = &shell_warning {
            println!("  Note: shortcuts/Apps & Features were skipped: {w}");
        }
        if let Some(w) = &uninstall_warning {
            println!("  Note: the original Arduino IDE was not uninstalled: {w}");
            println!("        You can uninstall it later from Windows Settings.");
        }
    }

    // ---- Launch -----------------------------------------------------------
    let should_launch = args.launch.unwrap_or(false);
    let should_launch = if args.silent {
        should_launch
    } else {
        prompt("Launch Arduino Ride now?", true)?
    };
    if should_launch {
        if let Err(e) = launch_app(&install_dir) {
            eprintln!("Could not launch Arduino Ride: {e}");
        }
    }

    if !args.silent {
        print!("Press Enter to close setup...");
        let _ = io::stdout().flush();
        let mut line = String::new();
        let _ = io::stdin().read_line(&mut line);
    }
    Ok(())
}

fn main() {
    if let Err(e) = run() {
        eprintln!("Setup failed: {e}");
        std::process::exit(1);
    }
}
