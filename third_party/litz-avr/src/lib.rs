//! Pure-Rust AVR8 interpreter, vendored from [`litz-avr`](https://crates.io/crates/litz-avr) 0.17.0.
//!
//! This is the upstream core (`cpu`, `device`, `hex`, `machine`, `peripherals`) with the
//! optional `litz-board` chip bridge removed, so Arduino Ride can embed the ATmega328P,
//! ATmega2560, ATmega32U4 and ATtiny85 emulator without pulling the whole Litz board stack.
//! See `LICENSE` (Apache-2.0) and `NOTICE.md` in this directory.

#![forbid(unsafe_code)]

pub mod cpu;
pub mod device;
pub mod hex;
pub mod machine;
pub mod peripherals;

pub use cpu::{
    Cpu, DataBus, FLASH_SIZE, FLASH_WORDS, Fault, RAMEND, SRAM_END, SRAM_SIZE, SRAM_START, Sreg,
};
pub use device::{
    ATMEGA32U4, ATMEGA328P, ATMEGA2560, ATTINY85, AdcConfig, ComparePin, Device, DifferentialKind,
    ExtIntSpec, Features, FlagMasks, PinChangeSpec, PinNumbering, Port, PowerGate, PowerGateSpec,
    Regs, TimerKind, TimerRegs, TimerSpec, TimerVectors, UsartSpec, Vectors,
};
pub use hex::{HexError, load_hex, looks_like_hex, parse_hex};
pub use machine::{LoadError, Machine, Stop};
pub use peripherals::eeprom::{EEPROM_SIZE, WRITE_CYCLES as EEPROM_WRITE_CYCLES};
pub use peripherals::usi::Usi;
pub use peripherals::{
    Adc, Eeprom, Gpio, I2cRead, I2cWrite, INTERRUPT_CYCLES, PORT_B, PORT_C, PORT_D, Peripherals,
    Spi, SpiTransfer, Timer, Timer0, Timer1, Timer2, Twi, Usart0, Usb, Watchdog, byte_address_for,
    digital_to_port, port_to_digital, vector, word_address_for,
};
