//! Arduino Ride — a native Rust rewrite of the Arduino IDE 2.x.
//!
//! The crate is split into a GUI-independent core (CLI wrapper, sketch
//! management, preferences, syntax highlighting, formatting) and the `app`
//! module that renders the desktop interface with egui.

pub mod app;
pub mod cli;
pub mod examples;
pub mod format;
pub mod mcp;
pub mod migrate;
pub mod model;
pub mod settings;
pub mod sim;
pub mod sketches;
pub mod syntax;
