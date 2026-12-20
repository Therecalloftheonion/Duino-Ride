//! Arduino hardware simulation for the AI MCP server.
//!
//! A simulated AVR MCU (ATmega328P / ATmega2560 / ATmega32U4 / ATtiny85) runs
//! real firmware compiled by `arduino-cli`, with a virtual I2C bus carrying
//! OLED and character-LCD displays, injectable digital/analog/serial inputs
//! and observable GPIO, PWM, UART and display outputs.

pub mod board;
pub mod bus;
pub mod display;
pub mod session;

pub use board::{expand_fqbn, resolve_board, supported_boards, BoardSpec};
pub use bus::{DisplayBus, DisplayRequest};
pub use display::{encode_png, DisplayCapture};
pub use session::{
    CompileSummary, DiagnosticSummary, EdgeRecord, ManagerOptions, MemorySummary, Session,
    SimError, SimManager, StartRequest,
};
