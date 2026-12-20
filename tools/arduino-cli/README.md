# Arduino CLI (bundled for Windows)

`arduino-cli.exe` in this folder is the unmodified official Arduino CLI
**v1.6.0** release for Windows x86_64, the same version pinned by Arduino IDE
2.3.12.

- Source: https://github.com/arduino/arduino-cli
- Release: https://github.com/arduino/arduino-cli/releases/tag/v1.6.0
- License: GPL-3.0-or-later (see the upstream repository)

Arduino Ride invokes this binary as a separate process for compiling,
uploading, board/library management and the serial monitor. On other
platforms (or to refresh it), run `scripts/download-cli.ps1` from the
repository root, or install Arduino CLI and set its path in Preferences.
