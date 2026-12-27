# Changelog

## [1.0.1] - 03:00 CET 27-12-2026

### Fixed

- When a replaced file has a leftover `NAME.vita-old` of an earlier cut replace, that copy is kept as `NAME.vita-old-1`.
  Before, it was deleted.

## [1.0.0] - 21:05 CET 26-12-2026

First release.

### Added

- 14 tools for a PlayStation Vita with VitaCompanion, over USB or Wi-Fi.
- `deploy` installs a `.vpk` or replaces single files of an application, starts it, waits, and returns a screenshot.
- `input` presses buttons, pushes sticks, touches and swipes. Nothing stays held down when a call ends early.
- `crash_report` explains the newest crash dump, with functions and source lines from the application's ELF file.
- `read_log` shows the end of a log file and goes on from there in the next call.
- Files: list, read, download, upload and delete. Existing files are replaced only with `overwrite: true`.
- System files, account and licence files, and packages that remount the partitions of the firmware are refused. A kernel
  plugin or full access to the console needs `accept_findings: true`, and the answer names it.
- A `target` is a serial device or a private IPv4 address. Host names and public addresses are refused.
- Every call ends before a 60 s client timeout, or reports progress. A cancelled call frees the console.
- A `vita` skill for agents.

[1.0.1]: https://github.com/MattFor/vita-mcp/releases/tag/v1.0.1
[1.0.0]: https://github.com/MattFor/vita-mcp/releases/tag/v1.0.0
