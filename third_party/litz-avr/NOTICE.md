# Third-party notice: litz-avr

`third_party/litz-avr/` contains the AVR8 emulator core from **litz-avr 0.17.0**
(https://crates.io/crates/litz-avr, https://github.com/Litz-Sim/litz), Copyright the Litz
contributors, licensed under the Apache License 2.0 (see `LICENSE` in this directory).

Local changes relative to the published crate:

- Removed the `chip` module / `AvrChip` board bridge and the `litz-board` and `litz-core`
  dependencies; only the standalone `Machine` emulator and its peripherals are used.
- Added this notice and a minimal `Cargo.toml`/`lib.rs`.
- Added `Machine::run_batched` in `machine.rs`: retires up to 32 cycles of
  instructions and advances peripherals once per batch instead of once per
  instruction (about 12-15x faster simulation, with 2 us timing granularity).
- Corrected the ATmega32U4 Port F pin mask from `0xCF` to `0xF3` in
  `device.rs` so the bonded pins PF0, PF1, PF4, PF5, PF6 and PF7 (Arduino
  Leonardo/Micro A0-A3 and D20/D21) exist on the port, matching the datasheet.
- Modelled the ATmega32U4 `PLLCSR` lock flag (`PLOCK`, data address 0x49) in
  `peripherals.rs`: it reads as locked while `PLLE` is set, so the Arduino AVR
  core's startup PLL wait terminates instead of hanging the Leonardo/Micro.
- Fixed the scripted USB host in `peripherals/usb.rs` so the stock Arduino
  Leonardo/Micro USB CDC stack enumerates and Serial works:
  - `UDINT` flags clear on writing zero (`udint &= value`), matching the core's
    `UDINT &= ~(EORSTI | SOFI)`.
  - Start-of-frame interrupts fire every 1 ms so `USB_Flush` releases pending
    IN data (needed for small `Serial.print` writes).
  - `UERST` resets endpoint banks/flags without disabling the endpoints that
    `InitEndpoints()` just configured.
  - `UEINTX.RWAL` and `UEBCLX` are synthesised from bank occupancy so
    `USB_SendSpace`/`ReadWriteAllowed` work.
  - Control-transfer status stages complete automatically instead of waiting
    for firmware to touch endpoint 0 flags.
  - Added the read-only `Usb::host_debug()` diagnostic helper.

All emulator logic (`cpu.rs`, `device.rs`, `hex.rs`, `machine.rs`, `peripherals.rs`,
`peripherals/*.rs`) is unmodified upstream code.
