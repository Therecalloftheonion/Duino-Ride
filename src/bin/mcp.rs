//! `arduino-ride-mcp` - Model Context Protocol server exposing the Arduino
//! Ride AVR simulator to AI agents over stdio.

use arduino_ride::mcp::McpServer;
use arduino_ride::sim::{ManagerOptions, SimManager};
use serde_json::{json, Value};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::panic::AssertUnwindSafe;
use std::path::PathBuf;

const USAGE: &str = r#"Arduino Ride AI Simulator - MCP server (stdio, JSON-RPC 2.0)

Runs real Arduino sketches on a simulated AVR MCU so AI agents can see display
screens, inject inputs and observe outputs. Add it to any MCP client (Claude
Desktop/Code, Cursor, Codex, OpenCode, ...) as a stdio server.

USAGE:
    arduino-ride-mcp [OPTIONS]

OPTIONS:
    --workspace <DIR>       Base folder for relative sketch/firmware/screenshot paths
                            (default: current directory; env ARDUINO_RIDE_MCP_WORKSPACE)
    --cli <PATH>            arduino-cli executable (default: Arduino Ride setting,
                            env ARDUINO_CLI_PATH, bundled/next-to-exe/PATH search)
    --cli-config-dir <DIR>  Use arduino-cli's --config-dir with this folder
                            (env ARDUINO_RIDE_MCP_CLI_CONFIG_DIR)
    --cli-config <FILE>     Use arduino-cli's --config-file with this YAML
                            (env ARDUINO_RIDE_MCP_CLI_CONFIG / ARDUINO_RIDE_CLI_CONFIG)
    --config-dir <DIR>      Arduino Ride config/settings folder
                            (default: env ARDUINO_RIDE_CONFIG_DIR or the normal app config dir)
    --print-config          Print an MCP client configuration JSON block for this
                            executable (with the options above) and exit
    -h, --help              Show this help
    -V, --version           Show version

By default the server reuses Arduino Ride's settings.json and managed
arduino-cli.yaml (so imported sketchbook, libraries, cores and board URLs are
available to compiles). It speaks newline-delimited JSON-RPC on stdin/stdout;
stdout is reserved for protocol messages.

Example MCP client entry:
    {
      "mcpServers": {
        "arduino-ride": {
          "command": "C:\\Users\\<you>\\AppData\\Local\\Programs\\Arduino Ride\\arduino-ride-mcp.exe",
          "args": []
        }
      }
    }

Tools: arduino_ride_info, arduino_compile, sim_start, sim_run, sim_set_pin,
sim_set_analog, sim_serial_send, sim_screenshot, sim_get_state, sim_get_serial,
sim_attach_display, sim_reset, sim_stop.
"#;

struct ParsedArgs {
    options: ManagerOptions,
    print_config: bool,
}

fn parse_args() -> Result<Option<ParsedArgs>, String> {
    let mut options = ManagerOptions::default();
    let mut print_config = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                print!("{USAGE}");
                return Ok(None);
            }
            "-V" | "--version" => {
                println!("arduino-ride-mcp {}", env!("CARGO_PKG_VERSION"));
                return Ok(None);
            }
            "--workspace" => {
                let v = args
                    .next()
                    .ok_or_else(|| "--workspace requires a directory path".to_owned())?;
                options.workspace = Some(PathBuf::from(v));
            }
            "--cli" => {
                let v = args
                    .next()
                    .ok_or_else(|| "--cli requires a path to arduino-cli".to_owned())?;
                options.cli = Some(PathBuf::from(v));
            }
            "--cli-config" => {
                let v = args
                    .next()
                    .ok_or_else(|| "--cli-config requires a YAML config file".to_owned())?;
                options.cli_config = Some(PathBuf::from(v));
            }
            "--cli-config-dir" => {
                let v = args
                    .next()
                    .ok_or_else(|| "--cli-config-dir requires a directory".to_owned())?;
                options.cli_config_dir = Some(PathBuf::from(v));
            }
            "--config-dir" => {
                let v = args
                    .next()
                    .ok_or_else(|| "--config-dir requires a directory".to_owned())?;
                options.config_dir = Some(PathBuf::from(v));
            }
            "--print-config" => print_config = true,
            other => {
                return Err(format!(
                    "Unknown option: {other}\nRun `arduino-ride-mcp --help` for usage."
                ));
            }
        }
    }
    Ok(Some(ParsedArgs {
        options,
        print_config,
    }))
}

fn absolute(path: &std::path::Path) -> String {
    let resolved = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(path))
            .unwrap_or_else(|_| path.to_path_buf())
    };
    resolved.to_string_lossy().into_owned()
}

fn print_client_config(options: &ManagerOptions) -> Result<(), String> {
    let command = std::env::current_exe()
        .map(|p| p.to_string_lossy().into_owned())
        .map_err(|e| format!("Could not determine the server executable path: {e}"))?;
    let mut args: Vec<String> = Vec::new();
    let mut push = |flag: &str, value: &Option<PathBuf>| {
        if let Some(path) = value {
            args.push(flag.to_owned());
            args.push(absolute(path));
        }
    };
    push("--workspace", &options.workspace);
    push("--cli", &options.cli);
    push("--cli-config", &options.cli_config);
    push("--cli-config-dir", &options.cli_config_dir);
    push("--config-dir", &options.config_dir);
    let config = json!({
        "mcpServers": {
            "arduino-ride": {
                "command": command,
                "args": args,
            }
        }
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&config).map_err(|e| e.to_string())?
    );
    Ok(())
}

fn write_message(out: &mut impl Write, response: &Value, framed: bool) -> io::Result<()> {
    let body = response.to_string();
    if framed {
        write!(out, "Content-Length: {}\r\n\r\n", body.len())?;
        out.write_all(body.as_bytes())?;
    } else {
        out.write_all(body.as_bytes())?;
        out.write_all(b"\n")?;
    }
    out.flush()
}

/// Handles one message text; returns the serialized response string (if any)
/// alongside the parsed request id used for a panic fallback response.
fn process_text(server: &mut McpServer, text: &str) -> Option<String> {
    let message: Value = match serde_json::from_str(text.trim()) {
        Ok(v) => v,
        Err(e) => {
            let err = json!({
                "jsonrpc": "2.0",
                "id": Value::Null,
                "error": { "code": -32700, "message": format!("Parse error: {e}") }
            });
            return Some(err.to_string());
        }
    };
    let fallback_id = message
        .get("id")
        .cloned()
        .or_else(|| {
            message
                .as_array()
                .and_then(|items| items.iter().find_map(|item| item.get("id").cloned()))
        })
        .unwrap_or(Value::Null);
    match std::panic::catch_unwind(AssertUnwindSafe(|| server.handle(message))) {
        Ok(response) => response.map(|v| v.to_string()),
        Err(_) => Some(
            json!({
                "jsonrpc": "2.0",
                "id": fallback_id,
                "error": { "code": -32603, "message": "Internal error while handling the request" }
            })
            .to_string(),
        ),
    }
}

fn serve(server: &mut McpServer) -> io::Result<()> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = BufReader::new(stdin.lock());
    let mut out = stdout.lock();
    let mut line = String::new();
    loop {
        line.clear();
        let read = reader.read_line(&mut line)?;
        if read == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        // Tolerate LSP-style Content-Length framing in addition to the MCP
        // stdio newline-delimited JSON framing.
        let lower = trimmed.to_ascii_lowercase();
        if lower.starts_with("content-length:") {
            let mut length: Option<usize> = None;
            let mut header = trimmed.to_owned();
            loop {
                if let Some(rest) = header.to_ascii_lowercase().strip_prefix("content-length:") {
                    if length.is_none() {
                        length = rest.trim().parse::<usize>().ok();
                    }
                }
                let mut next = String::new();
                let n = reader.read_line(&mut next)?;
                if n == 0 || next.trim().is_empty() {
                    break;
                }
                header = next;
            }
            let Some(length) = length else {
                let err = json!({
                    "jsonrpc": "2.0", "id": Value::Null,
                    "error": { "code": -32700, "message": "Invalid Content-Length header" }
                });
                write_message(&mut out, &err, true)?;
                continue;
            };
            let mut body = vec![0u8; length];
            reader.read_exact(&mut body)?;
            let text = String::from_utf8_lossy(&body).into_owned();
            if let Some(response) = process_text(server, &text) {
                let value: Value = serde_json::from_str(&response).unwrap_or_else(|_| {
                    json!({"jsonrpc":"2.0","id":null,"error":{"code":-32603,"message":"Internal serialization error"}})
                });
                write_message(&mut out, &value, true)?;
            }
            continue;
        }
        if let Some(response) = process_text(server, trimmed) {
            let value: Value = serde_json::from_str(&response).unwrap_or_else(|_| {
                json!({"jsonrpc":"2.0","id":null,"error":{"code":-32603,"message":"Internal serialization error"}})
            });
            write_message(&mut out, &value, false)?;
        }
    }
    Ok(())
}

fn main() {
    let parsed = match parse_args() {
        Ok(v) => v,
        Err(e) => {
            eprintln!("arduino-ride-mcp: {e}");
            std::process::exit(2);
        }
    };
    let Some(parsed) = parsed else {
        return;
    };
    if parsed.print_config {
        if let Err(e) = print_client_config(&parsed.options) {
            eprintln!("arduino-ride-mcp: {e}");
            std::process::exit(1);
        }
        return;
    }
    let manager = SimManager::new(parsed.options);
    let mut server = McpServer::new(manager);
    if let Err(e) = serve(&mut server) {
        eprintln!("arduino-ride-mcp: stdio error: {e}");
        std::process::exit(1);
    }
}
